pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Brulion

// SettingsView — route "settings" ({section?}). Sections: General (language, "Run the intro
// again": AppController.restartIntro()), Appearance (theme,
// accent colour with presets and BAccentDialog, light and dark backgrounds, text size, interface
// font, density, reduce motion, back to the default look after a confirmation —
// AppSettings.resetAppearance(), Theme inputs; Themes: the notebook's theme pages —
// qml/shell/ShellThemePages, ThemePages; Layout: sidebar entries and sections, the bottom
// navigation's buttons, the quick note button),
// Editor (font — serif, sans or any installed family —, code font, size, line spacing, width,
// source mode, spell checking — on/off, in the whole page, its languages, the personal dictionary's dialog, shown only
// where SpellCheck.available —, word count, focus mode, typewriter scrolling, Vim keys; font pickers:
// BFontPickerDialog, not in the browser), Keyboard shortcuts (qml/shell/ShellShortcutSettings: the
// commands' shortcuts), Notebook (the vault's shared settings in
// .brulion/config.json: the note modes of new pages and of the journal, journal folder and file
// names, attachments, templates, default reminder time, first day of the week), Search
// (qml/attachments/AttachmentSettings: PDFs and pictures in the search, OCR and its languages, the
// device's cache; qml/shell/ShellSemanticSettings: search by meaning and its model), Reminders (on/off, permissions on Android and in the
// browser, the sounds of reminders and alarms — qml/notify/ReminderSoundSetting —, snooze, alarm
// length, Android's background check of the notes, test notification), Sync (qml/io/SyncSettings: status,
// the sync center, the Nextcloud account), Backups (qml/shell/ShellBackupSettings), Privacy
// (qml/shell/ShellPrivacySettings: the app lock, the encrypted notes' session), Automation
// (qml/shell/ShellAutomationSettings: brulion:// links, the notebook's key), Application (close to tray, the event log and its
// detailed mode, version, licence, source code; on the desktop "For developers": the switch
// that lets AI agents drive the running app, AppController.remoteControl).
//
// One section at a time: wide windows list the sections on the left, choosing one replaces the
// route's section (no history entry); opened without one, Settings shows the section shown last on
// this device — Appearance at first (AppSettings "ui/settings/section"). Narrow ones (phones) start on a list of the sections in
// groups drawn as the page's menu sheet — the notebook's row on top, each section a row with its
// line icon, a thin line between groups; a row opens its section as a step of the history, so
// Back returns to the list.
Item {
    id: root

    property var route: ({})
    readonly property string title: qsTr("Settings")
    /// The route's section; without one the section shown last (this device's), at first
    /// Appearance — not General, two rows on an empty page (UX benchmark round 3, `settings`).
    property string section: AppController.routeText(route, "section") !== "" ? AppController.routeText(route, "section")
                                                                              : root.lastSection()
    function lastSection(): string {
        const last = "" + AppSettings.value("ui/settings/section", "")
        return last !== "" && root.sectionKey(root.indexOfSection(last)) === last ? last : "appearance"
    }
    onSectionChanged: {
        if (AppController.routeText(route, "section") !== "")
            AppSettings.setValue("ui/settings/section", root.section)
    }
    /// Narrow windows without a section in the route: the list of the sections.
    readonly property bool home: Theme.narrow && AppController.routeText(route, "section") === ""
    /// The route's section in `sections` (General for an unknown one, as sectionComponent()).
    readonly property int sectionIndex: indexOfSection(section)
    function indexOfSection(key: string): int {
        for (let i = 0; i < sections.length; ++i) {
            if (sectionKey(i) === key)
                return i
        }
        return 0
    }
    function sectionKey(i: int): string {
        return i >= 0 && i < sections.length ? AppController.routeText(sections[i], "key") : ""
    }
    function openSection(key: string): void {
        if (key !== "" && key !== section)
            AppController.replaceRoute({ view: "settings", section: key })
    }
    /// From the list of sections (narrow windows): a step of the history.
    function enterSection(key: string): void {
        AppController.navigate({ view: "settings", section: key })
    }
    /// The list's groups of sections (narrow windows): their sections' keys (comma-separated, in
    /// order). Keyboard shortcuts only with a keyboard (not on touch UIs).
    readonly property list<string> homeGroupKeys: ["appearance,editor", "reminders,search,extensions,ai", "sync,backups,privacy",
                                                  Theme.touchUi ? "general,automation,app" : "general,shortcuts,automation,app"]
    /// Section `i`'s `field` ("" for none).
    function sectionField(i: int, field: string): string {
        return i >= 0 && i < sections.length ? AppController.routeText(sections[i], field) : ""
    }
    /// A section's title by its key.
    function sectionTitle(key: string): string {
        return root.sectionField(root.indexOfSection(key), "title")
    }
    /// A section's icon by its key.
    function sectionIcon(key: string): string {
        return root.sectionField(root.indexOfSection(key), "iconName")
    }
    /// The sections ({ key, title, iconName }).
    readonly property list<var> sections: [
        { key: "general", title: qsTr("General"), iconName: "settings" },
        { key: "appearance", title: qsTr("Appearance"), iconName: "palette" },
        { key: "editor", title: qsTr("Editor"), iconName: "pencil" },
        { key: "shortcuts", title: qsTr("Keyboard shortcuts"), iconName: "keyboard" },
        { key: "vault", title: qsTr("Notebook"), iconName: "notebook-pen" },
        { key: "search", title: qsTr("Search"), iconName: "search" },
        { key: "reminders", title: qsTr("Reminders"), iconName: "bell" },
        { key: "extensions", title: qsTr("Extensions"), iconName: "puzzle" },
        { key: "ai", title: qsTr("AI"), iconName: "sparkles" },
        { key: "sync", title: qsTr("Sync"), iconName: "folder-sync" },
        { key: "backups", title: qsTr("Backups"), iconName: "hard-drive" },
        { key: "privacy", title: qsTr("Privacy"), iconName: "shield-check" },
        { key: "automation", title: qsTr("Automation"), iconName: "zap" },
        { key: "app", title: qsTr("Application"), iconName: "info" }
    ]

    function sectionComponent(id: string): Component {
        switch (id) {
        case "appearance": return appearanceSection
        case "editor": return root.settingsAtrament ? editorAtramentSection : editorSection
        case "shortcuts": return shortcutsSection
        case "vault": return root.settingsAtrament ? vaultAtramentSection : vaultSection
        case "reminders": return root.settingsAtrament ? remindersAtramentSection : remindersSection
        case "search": return searchSection
        case "extensions": return extensionsSection
        case "ai": return aiSection
        case "sync": return syncSection
        case "backups": return backupsSection
        case "privacy": return privacySection
        case "automation": return automationSection
        case "app": return root.settingsAtrament ? appAtramentSection : appSection
        default: return root.settingsAtrament ? generalAtramentSection : generalSection
        }
    }

    /// The sections drawn by Atrament (Settings → Editor, AppSettings.viewsAtrament, or
    /// `--atrament-views`; where Atrament is built): General's group as SettingsAtramentGroup
    /// (docs/ATRAMENT.md "The views in Atrament (M3)", step 9).
    readonly property bool settingsAtrament: DeviceInfo.atrament && (AppSettings.viewsAtrament || DevTools.atramentViews)
    /// General's rows as SettingsAtramentGroup takes them: what generalSection's rows show (a
    /// choice's options a list property of their own: an array literal does not compile inside an
    /// object literal).
    readonly property list<var> languageOptions: [{ value: "en", text: "English" }, { value: "pl", text: "Polski" }, { value: "de", text: "Deutsch" }]
    function generalRows(): list<var> {
        return [
            { key: "language", kind: "choice", title: qsTr("Language"),
              description: qsTr("The language of menus and messages."),
              options: root.languageOptions, value: AppSettings.language },
            { key: "intro", kind: "button", title: qsTr("Intro"),
              description: qsTr("Language, look and permissions, step by step. The notebook closes until the end."),
              text: qsTr("Run the intro again"), icon: "sparkles" }
        ]
    }
    /// What a group drawn by Atrament asks (views/atrament/settingsview.h's actions): what the QML
    /// rows' controls do.
    MapHolder { id: settingInfo }
    function atramentSettingsAction(action: string, args: var): void {
        // (A move apart: a fourth read of the map after the calls does not compile.)
        if (action === "move") {
            root.moveAction(args)
            return
        }
        settingInfo.map = args
        const key = "" + AppController.routeText(settingInfo.map, "key")
        // (A switch's or a plain choice's key is AppSettings' property: set as given.)
        const text = "" + AppController.routeText(settingInfo.map, "value")
        const on = AppController.routeFlag(settingInfo.map, "on")
        if (action === "toggle" && key === "deviceScopes")
            Workspace.chats.setDeviceScopeOf(text, on)
        else if (action === "toggle" && key !== "sidebarItems")
            root.toggleSetting(key, on)
        else if (action === "toggle")
            root.showSidebarItem(text, on)
        else if (action === "edit")
            root.editConfig(key)
    }
    property point mappedPoint: Qt.point(0, 0)
    /// A row of the group drawn by Atrament (top and bottom in the group) shown in the page: the
    /// least scroll that does (a control reached by Tab below the window's edge).
    function revealGroupRow(group: Item, top: int, bottom: int): void {
        if (group === null)
            return
        // (The points kept in a typed property first: a lookup on a mapped point of a shadowable
        // item does not compile.)
        root.mappedPoint = flick.contentItem.mapFromItem(group, 0, top)
        const from = root.mappedPoint.y - flick.margin
        root.mappedPoint = flick.contentItem.mapFromItem(group, 0, bottom)
        const to = root.mappedPoint.y + flick.margin
        if (from < flick.contentY)
            flick.contentY = Math.max(0, from)
        else if (to > flick.contentY + flick.height)
            flick.contentY = Math.max(0, Math.min(flick.contentHeight - flick.height, to - flick.height))
    }
    /// A switch of a group drawn by Atrament: AppSettings' property of its key, or where the
    /// Application section's others live.
    function toggleSetting(key: string, on: bool): void {
        if (key === "startAtLogin")
            AppController.startAtLogin = on
        else if (key === "detailedLog")
            Logs.detailed = on
        else if (key === "checkUpdates")
            AppController.updates.enabled = on
        else if (key === "remoteControl")
            AppSettings.setValue("devtools/remoteControl", on)
        else if (Js.startsWith(key, "fc:"))
            root.setFlashcardsFlag(Js.substringFrom(key, 3), on)
        else
            QmlCall.set(AppSettings, key, on)
    }
    /// The Layout group's check boxes and ↑ / ↓ (their own functions: an AppSettings call after
    /// another call in one function does not compile).
    function showSidebarItem(id: string, shown: bool): void {
        AppSettings.setSidebarItemShown(id, shown)
    }
    MapHolder { id: moveInfo }
    function moveAction(args: var): void {
        moveInfo.map = args
        const id = "" + AppController.routeText(moveInfo.map, "value")
        const by = 0 + AppController.routeInt(moveInfo.map, "by", 0)
        AppSettings.moveSidebarSection(id, by)
    }
    /// The notebook's settings drawn by Atrament: a value saved to its config (a number given as
    /// text, from a choice: the config parses it), the field's error when the config refuses it.
    property var configErrors: ({})
    function saveConfig(name: string, value: string): void {
        // (Every argument made right before its call: one made before another call does not compile.)
        const refused = root.invalidConfigText(name)
        const typed = name === "weekStartsOn" ? 0 + Js.toNumber(value) : value
        const ok = Workspace.setConfig(Js.withKey({}, name, typed))
        const errorText = ok ? "" : refused
        root.configErrors = Js.withKey(root.configErrors, name, errorText)
    }
    /// A field's text edited (its key "config:<name>").
    function editConfig(key: string): void {
        const text = "" + AppController.routeText(settingInfo.map, "text")
        if (Js.startsWith(key, "config:"))
            root.saveConfig(Js.substringFrom(key, 7), text)
        else if (Js.startsWith(key, "fc:"))
            root.saveFlashcards(Js.substringFrom(key, 3), text)
        else if (key === "flashcardsTags")
            root.saveDeckTags(text)
        else
            root.editAiSetting(key, text)
    }
    /// The Extensions group drawn by Atrament: a key of the notebook's flashcard settings
    /// (config.json "flashcards"), its refusal the field's error (ConfigField's FlashcardsField).
    property var flashcardsErrors: ({})
    function saveFlashcards(name: string, value: string): void {
        const change = Js.withKey({}, name, value)
        const ok = Workspace.setConfig({ flashcards: change })
        root.flashcardsErrors = Js.withKey(root.flashcardsErrors, name, ok ? "" : qsTr("This value cannot be used."))
    }
    function setFlashcardsFlag(name: string, on: bool): void {
        const change = Js.withKey({}, name, on)
        Workspace.setConfig({ flashcards: change })
    }
    /// The decks' tags: the notebook's when one is open, else this device's.
    function saveDeckTags(text: string): void {
        if (!Workspace.isOpen) {
            AppSettings.flashcardsTags = text
            return
        }
        const ok = Workspace.setConfig({ flashcards: { tags: text } })
        root.flashcardsErrors = Js.withKey(root.flashcardsErrors, "tags", ok ? "" : qsTr("This value cannot be used."))
    }
    function invalidConfigText(name: string): string {
        switch (name) {
        case "journalFileFormat": return qsTr("The format needs a day, a month and a year.")
        case "weeklyFileFormat": return qsTr("The format needs a year (yyyy) and a week (ww), other letters in 'quotes'.")
        case "monthlyFileFormat": return qsTr("The format needs a month and a year, and no day.")
        case "defaultReminderTime": return qsTr("Use HH:mm, e.g. 09:00.")
        }
        return qsTr("This value cannot be used.")
    }
    function openSettingsNote(): void {
        const path = Workspace.settingsNote !== "" ? Workspace.settingsNote : Workspace.moveSettingsToNote()
        if (path !== "")
            AppController.navigate({ view: "page", path: path })
    }
    /// The default reminder time's clock (its dialog is the section's).
    signal reminderTimeRequested()
    /// A text field of the notebook's config `name`: its value, its error.
    function configText(name: string): string {
        return "" + AppController.routeText(Workspace.config, name)
    }
    function configError(name: string): string {
        return "" + AppController.routeText(root.configErrors, name)
    }
    readonly property list<var> pageModeOptions: [
        { value: "document", text: qsTr("Document"), icon: "file-text" },
        { value: "outline", text: qsTr("Outline"), icon: "list" }
    ]
    readonly property list<var> weekStartOptions: [
        { value: 1, text: qsTr("Monday") },
        { value: 7, text: qsTr("Sunday") },
        { value: 6, text: qsTr("Saturday") }
    ]
    /// The Notebook group's rows as SettingsAtramentGroup takes them: what vaultSection shows (its
    /// warnings stay QML, under the card).
    function vaultRows(): list<var> {
        // (The calls first: a call in an object literal's fields does not compile.)
        const noteWords = Workspace.settingsNote !== ""
                          ? qsTr("These settings are kept in the note “%1” too: edit them there, with your own comments, or here.").arg(Workspace.settingsNote)
                          : qsTr("Keep these settings in a note of the notebook — edited like any page, in its history, synced with it. Older versions of Brulion keep reading them.")
        const noteButton = Workspace.settingsNote !== "" ? qsTr("Open the note") : qsTr("Move into a note")
        const noteIcon = Workspace.settingsNote !== "" ? "file-text" : "file-input"
        const adopted = Workspace.config && Workspace.revision >= 0 && Workspace.isOpen ? root.adoptedSettings() : root.noStrings
        const obsidianWords = qsTr("Taken from the Obsidian vault's settings (.obsidian): %1. They are saved to .brulion/config.json when you change a setting here.")
                              .arg(root.obsidianLabels(adopted))
        const pageMode = "" + AppController.routeText(Workspace.config, "pageMode")
        const journalMode = "" + AppController.routeText(Workspace.config, "journalMode")
        const weekStart = 0 + AppController.routeInt(Workspace.config, "weekStartsOn", 1)
        const today = Workspace.journalPath(AppController.today())
        const thisWeek = Workspace.revision >= 0 ? root.periodicPath("week") : ""
        const thisMonth = Workspace.revision >= 0 ? root.periodicPath("month") : ""
        const journalsText = root.configText("journalsFolder")
        const journalsError = root.configError("journalsFolder")
        const journalNamesText = root.configText("journalFileFormat")
        const journalNamesError = root.configError("journalFileFormat")
        const journalTemplateText = root.configText("journalTemplate")
        const journalTemplateError = root.configError("journalTemplate")
        const weeklyText = root.configText("weeklyFolder")
        const weeklyError = root.configError("weeklyFolder")
        const weeklyNamesText = root.configText("weeklyFileFormat")
        const weeklyNamesError = root.configError("weeklyFileFormat")
        const weeklyTemplateText = root.configText("weeklyTemplate")
        const weeklyTemplateError = root.configError("weeklyTemplate")
        const monthlyText = root.configText("monthlyFolder")
        const monthlyError = root.configError("monthlyFolder")
        const monthlyNamesText = root.configText("monthlyFileFormat")
        const monthlyNamesError = root.configError("monthlyFileFormat")
        const monthlyTemplateText = root.configText("monthlyTemplate")
        const monthlyTemplateError = root.configError("monthlyTemplate")
        const templatesText = root.configText("templatesFolder")
        const templatesError = root.configError("templatesFolder")
        const attachmentsText = root.configText("attachmentsFolder")
        const attachmentsError = root.configError("attachmentsFolder")
        const newPagesText = root.configText("newPagesFolder")
        const newPagesError = root.configError("newPagesFolder")
        const reminderTimeText = root.configText("defaultReminderTime")
        const reminderTimeError = root.configError("defaultReminderTime")
        const clock = { key: "reminderTimeClock", icon: "clock", label: qsTr("Pick a time on a clock") }
        let rows = root.noSettingRows
        rows = Js.appended(rows, { key: "openAnotherNotebook", kind: "button", title: Workspace.name, description: Workspace.rootPath,
                                   text: qsTr("Open another…"), icon: "folder-open" })
        rows = Js.appended(rows, { key: "followsOutsideLinks", kind: "switch", title: qsTr("Follow links to folders outside the notebook"),
                                   description: qsTr("On this device only. The files of a linked folder are listed, synced and editable here."),
                                   on: AppSettings.followsOutsideLinks })
        rows = Js.appended(rows, { key: "config:pageMode", kind: "choice", title: qsTr("Default mode of new pages"),
                                   description: qsTr("For pages that do not choose a mode themselves. The new-page dialog starts with it."),
                                   options: root.pageModeOptions, value: pageMode })
        rows = Js.appended(rows, { key: "config:journalMode", kind: "choice", title: qsTr("Journal mode"),
                                   description: qsTr("Daily notes as an outline (like Logseq) or as documents. A day switched on its own keeps its mode."),
                                   options: root.pageModeOptions, value: journalMode })
        rows = Js.appended(rows, { key: "settingsNote", kind: "button", title: qsTr("Settings in a note"), description: noteWords,
                                   text: noteButton, icon: noteIcon })
        if (adopted.length > 0)
            rows = Js.appended(rows, { key: "saveObsidianSettings", kind: "button", title: qsTr("Settings from Obsidian"),
                                       description: obsidianWords, text: qsTr("Save to the notebook"), icon: "check" })
        rows = Js.appended(rows, { key: "config:journalsFolder", kind: "field", title: qsTr("Journal folder"), description: qsTr("Where the daily pages are kept. Empty: the top of the notebook."), text: journalsText, error: journalsError, icon: "folder", placeholder: "" })
        rows = Js.appended(rows, { key: "config:journalFileFormat", kind: "field", title: qsTr("Journal file names"), description: qsTr("Date format, e.g. yyyy-MM-dd or dd.MM.yyyy. Today: %1").arg(today), text: journalNamesText, error: journalNamesError, icon: "", placeholder: "" })
        rows = Js.appended(rows, { key: "config:journalTemplate", kind: "field", title: qsTr("Journal template"), description: qsTr("New daily pages start with this page."), text: journalTemplateText, error: journalTemplateError, icon: "file-text", placeholder: "" })
        rows = Js.appended(rows, { key: "config:weeklyFolder", kind: "field", title: qsTr("Weekly notes folder"), description: qsTr("Empty: the top of the notebook. Open this week's note with Ctrl+Alt+W or a week number in the calendar."), text: weeklyText, error: weeklyError, icon: "folder", placeholder: qsTr("(top level)") })
        rows = Js.appended(rows, { key: "config:weeklyFileFormat", kind: "field", title: qsTr("Weekly note file names"), description: qsTr("yyyy is the week's year, ww its number (w without a leading zero), text in 'quotes'. This week: %1").arg(thisWeek), text: weeklyNamesText, error: weeklyNamesError, icon: "", placeholder: "" })
        rows = Js.appended(rows, { key: "config:weeklyTemplate", kind: "field", title: qsTr("Weekly note template"), description: qsTr("New weekly notes start with this page: {{date}} is the Monday, {{end}} the Sunday, {{week}} the week's number."), text: weeklyTemplateText, error: weeklyTemplateError, icon: "file-text", placeholder: "" })
        rows = Js.appended(rows, { key: "config:monthlyFolder", kind: "field", title: qsTr("Monthly notes folder"), description: qsTr("Empty: the top of the notebook. Open this month's note with Ctrl+Alt+M or the month's title in the calendar."), text: monthlyText, error: monthlyError, icon: "folder", placeholder: qsTr("(top level)") })
        rows = Js.appended(rows, { key: "config:monthlyFileFormat", kind: "field", title: qsTr("Monthly note file names"), description: qsTr("Date format of the month, e.g. yyyy-MM or MMMM yyyy. This month: %1").arg(thisMonth), text: monthlyNamesText, error: monthlyNamesError, icon: "", placeholder: "" })
        rows = Js.appended(rows, { key: "config:monthlyTemplate", kind: "field", title: qsTr("Monthly note template"), description: qsTr("New monthly notes start with this page: {{date}} is the 1st, {{end}} the last day, {{month}} the month's name."), text: monthlyTemplateText, error: monthlyTemplateError, icon: "file-text", placeholder: "" })
        rows = Js.appended(rows, { key: "config:templatesFolder", kind: "field", title: qsTr("Templates folder"), description: "", text: templatesText, error: templatesError, icon: "folder", placeholder: "" })
        rows = Js.appended(rows, { key: "config:attachmentsFolder", kind: "field", title: qsTr("Attachments folder"), description: qsTr("Pasted images and dropped files go here."), text: attachmentsText, error: attachmentsError, icon: "folder", placeholder: "" })
        rows = Js.appended(rows, { key: "config:newPagesFolder", kind: "field", title: qsTr("Folder for new pages"), description: qsTr("Empty: the top of the notebook."), text: newPagesText, error: newPagesError, icon: "folder", placeholder: qsTr("(top level)") })
        rows = Js.appended(rows, { key: "config:defaultReminderTime", kind: "field", title: qsTr("Default reminder time"), description: qsTr("For reminders written without a time (⏰ 2026-10-15)."), text: reminderTimeText, error: reminderTimeError, icon: "clock", placeholder: "", extra: clock })
        rows = Js.appended(rows, { key: "config:weekStartsOn", kind: "choice", title: qsTr("First day of the week"),
                                   options: root.weekStartOptions, value: weekStart })
        return rows
    }
    readonly property list<string> noStrings: []
    readonly property list<var> snoozeOptions: [{ value: 5, text: qsTr("%1 min").arg(5) }, { value: 10, text: qsTr("%1 min").arg(10) },
                                                { value: 15, text: qsTr("%1 min").arg(15) }, { value: 30, text: qsTr("%1 min").arg(30) }]
    readonly property list<var> alarmRingOptions: [{ value: 1, text: qsTr("%1 min").arg(1) }, { value: 5, text: qsTr("%1 min").arg(5) },
                                                   { value: 10, text: qsTr("%1 min").arg(10) }, { value: 15, text: qsTr("%1 min").arg(15) }]
    readonly property list<var> backgroundCheckOptions: [{ value: 0, text: qsTr("Off") }, { value: 15, text: qsTr("%1 min").arg(15) },
                                                         { value: 30, text: qsTr("%1 min").arg(30) }, { value: 60, text: qsTr("1 h") }]
    /// Android's background check of the notes: its interval (0: off) as the Reminders group drawn
    /// by Atrament chose it last (AppSettings' value is no property to follow).
    property int backgroundCheckMinutes: AppSettings.value("reminders/backgroundCheckMinutes", 30)
    /// The background check's description: what it does, its last check (when, how many reminders,
    /// whether the notebook could be read and the sync went through) while it is on.
    function backgroundCheckNote(minutes: int, when: string, count: int, ok: bool, syncFailed: bool): string {
        const what = qsTr("While Brulion is closed, Android checks the notebook now and then, so reminders added on your other devices ring too.")
        if (minutes <= 0 || when === "")
            return what
        let done = ""
        if (!ok)
            done = qsTr("Last check %1: the notebook could not be read.").arg(when)
        else if (syncFailed)
            done = qsTr("Last check %1: %n reminder(s), the sync failed.", "", count).arg(when)
        else
            done = qsTr("Last check %1: %n reminder(s).", "", count).arg(when)
        return what + "\n" + done
    }
    /// A plain choice's value (as the row gave it: a number stays one) into AppSettings' `key`.
    function setChosen(key: string): void {
        QmlCall.set(AppSettings, key, settingInfo.map.value)
    }
    /// A choice or a swatch of a group drawn by Atrament that is more than its AppSettings
    /// property: what the QML row's control does; false: a plain one (set as given).
    function chooseSetting(key: string, value: string): bool {
        if (key === "accentColor" && value === "custom") {
            accentDialog.openWith(AppSettings.customAccent)
            return true
        }
        if (Js.startsWith(key, "config:")) {
            root.saveConfig(Js.substringFrom(key, 7), value)
            return true
        }
        if (key === "backgroundCheckMinutes") {
            const minutes = Js.toNumber(value)
            AppSettings.setValue("reminders/backgroundCheckMinutes", minutes)
            root.backgroundCheckMinutes = minutes
            return true
        }
        if (key === "editorFont") {
            if (value === "other") {
                fontPicker.openTarget("editor")
            } else {
                AppSettings.editorFontFamily = ""
                AppSettings.editorFont = value
            }
            return true
        }
        return false
    }
    /// A button of a group drawn by Atrament ("resetLook" is its section's: the confirmation there).
    function clickSetting(key: string): void {
        if (root.clickAppSetting(key))
            return
        if (key === "intro")
            AppController.restartIntro()
        else if (key === "uiFont")
            fontPicker.openTarget("ui")
        else if (key === "resetLook")
            root.resetLookRequested()
        else if (key === "monoFont")
            fontPicker.openTarget("mono")
        else if (key === "editorFontPick")
            fontPicker.openTarget("editor")
        else if (key === "spellDictionary")
            dictionaryDialog.open()
        else if (key === "layoutText")
            layoutTextDialog.openWith(AppSettings.layoutText())
        else if (key === "openAnotherNotebook")
            AppController.closeVault()
        else if (key === "settingsNote")
            root.openSettingsNote()
        else if (key === "saveObsidianSettings")
            Workspace.saveAdoptedConfig()
        else if (key === "reminderTimeClock")
            root.reminderTimeRequested()
    }
    // The AI group's pickers: a model file of one's own, its vision projector.
    FilePicker {
        id: ownModelPicker
        objectName: "aiOwnModelPicker"
        title: qsTr("Choose a model file (GGUF)")
        fileMode: FilePicker.OpenFile
        nameFilters: AppController.isAndroid ? [] : [qsTr("Models for llama.cpp (*.gguf)"), qsTr("All files (*)")]
        dark: Theme.dark
        colors: Theme.colors
        onAccepted: AppController.localAi.addModelFile(ownModelPicker.selectedFile)
    }
    FilePicker {
        id: projectorPicker
        objectName: "aiOwnProjectorPicker"
        title: qsTr("Choose its vision projector (mmproj-….gguf)")
        fileMode: FilePicker.OpenFile
        nameFilters: AppController.isAndroid ? [] : [qsTr("Models for llama.cpp (*.gguf)"), qsTr("All files (*)")]
        dark: Theme.dark
        colors: Theme.colors
        onAccepted: AppController.localAi.addProjector(projectorPicker.selectedFile)
    }
    // Who answers a new conversation: the menu of the AI group's button (QML's or Atrament's).
    BMenu {
        id: defaultPartnerMenu
        objectName: "aiDefaultPartnerMenu"
        Instantiator {
            model: root.aiPartners
            delegate: BMenuItem {
                id: defaultPartnerItem
                required property var modelData
                readonly property string partnerId: AppController.routeText(defaultPartnerItem.modelData, "id")
                objectName: "aiDefaultPartnerItem"
                text: AppController.routeText(defaultPartnerItem.modelData, "label")
                hint: AppController.routeText(defaultPartnerItem.modelData, "extension")
                iconName: defaultPartnerItem.partnerId === Workspace.chats.defaultPartner ? "check" : ""
                onTriggered: AppSettings.aiDefaultPartner = defaultPartnerItem.partnerId
            }
            onObjectAdded: (index, object) => defaultPartnerMenu.insertItem(index, object as Item)
            onObjectRemoved: (index, object) => defaultPartnerMenu.removeItem(object as Item)
        }
    }
    // The AI group's words and choices (its QML group's and the one drawn by Atrament).
    readonly property bool aiLocal: AppSettings.aiProvider === "local"
    readonly property list<var> aiProviders: [{ value: "anthropic", text: "Claude" }, { value: "openai", text: qsTr("OpenAI-compatible") }]
    readonly property list<var> aiProvidersWithLocal: [{ value: "anthropic", text: "Claude" }, { value: "openai", text: qsTr("OpenAI-compatible") }, { value: "local", text: qsTr("On this device") }]
    // Who may answer (Workspace.chats.partners()): the default's menu.
    property list<var> aiPartners: Workspace.chats.partners()
    Connections {
        target: Workspace.chats
        function onPartnersChanged(): void {
            root.aiPartners = Workspace.chats.partners()
        }
    }
    readonly property list<var> aiNotifyModes: [{ value: "always", text: qsTr("Always") }, { value: "background", text: qsTr("In the background") }, { value: "never", text: qsTr("Never") }]
    readonly property list<var> aiAutoArchiveChoices: [{ value: "never", text: qsTr("Never") }, { value: "1", text: qsTr("1 day") }, { value: "3", text: qsTr("3 days") }, { value: "7", text: qsTr("A week") }, { value: "30", text: qsTr("30 days") }]

    // The model on the device in words: the app's (adapted, seeing, reading text only)
    // or a file of the user's own, and which model looks at pictures for it.
    function aiLocalAbout(): string {
        const about = AppController.localAi.modelOwn ? root.aiOwnAbout() : root.aiKnownAbout()
        const seer = AppController.localAi.pictureModel
        if (seer === "")
            return about
        return about + "\n" + (AppController.localAi.pictureModelHere
                               ? qsTr("Pictures in notes are looked at by %1, which is on this device too: Brulion loads it for them in this one's place, which takes a few seconds more.").arg(seer)
                               : qsTr("To have pictures in notes looked at, download %1 too (choose it above): Brulion then loads it for them in this one's place.").arg(seer))
    }
    function aiKnownAbout(): string {
        if (AppController.localAi.modelAdapted)
            return qsTr("%1 is %2 by %3, trained further for Brulion's assistant: the best at working through your notes. Answers at once and reads text only.").arg(AppController.localAi.modelName).arg(AppController.localAi.modelBase).arg(AppController.localAi.modelBaseMaker)
        if (AppController.localAi.modelSees)
            return qsTr("%1 by %2 sees pictures — photos, scans, screenshots — and reads the text on them. It is the weakest of these models at working through a notebook step by step.").arg(AppController.localAi.modelName).arg(AppController.localAi.modelMaker)
        return qsTr("%1 by %2 reads text only. It searches the notebook and changes notes better than a model that sees pictures, not as well as the one trained for Brulion's assistant.").arg(AppController.localAi.modelName).arg(AppController.localAi.modelMaker)
    }
    function aiOwnAbout(): string {
        const about = qsTr("A model file of your own: %1. Brulion writes to it in its own chat format; the assistant gives it shorter tool results.").arg(AppController.localAi.modelDetails)
        const memory = AppController.localAi.memoryNote
        return memory === "" ? about : about + "\n" + memory
    }
    // Where the chosen model's files are, or what is left to download of them.
    function aiFilesAbout(): string {
        if (AppController.localAi.modelOwn)
            return root.aiOwnFilesAbout()
        const files = root.aiDownloadAbout()
        const shared = AppController.localAi.modelSharesWith
        if (shared === "")
            return files
        return files + "\n" + qsTr("Shares a file with %1: it is downloaded once and kept while either of them is on this device.").arg(shared)
    }
    function aiDownloadAbout(): string {
        if (AppController.localAi.modelHere)
            return qsTr("On this device (%1). The model answers without the internet.").arg(AppController.localAi.modelSize)
        if (AppController.localAi.checking)
            return qsTr("Checking the downloaded files…")
        if (AppController.localAi.downloading)
            return qsTr("Downloading: %1. You can leave this page; a download that stops goes on from where it was.").arg(AppController.localAi.progressText)
        if (AppController.localAi.downloadError !== "")
            return qsTr("The download stopped (%1). Download again: it goes on from where it was.").arg(AppController.localAi.downloadError)
        if (AppController.localAi.modelLeft === "")
            return qsTr("Its files are already on this device: nothing left to download.")
        if (AppController.localAi.modelLeft !== AppController.localAi.modelSize)
            return qsTr("Partly on this device: %1 of %2 left to download from Hugging Face, best over Wi-Fi.").arg(AppController.localAi.modelLeft).arg(AppController.localAi.modelSize)
        return qsTr("Not on this device yet: %1 to download from Hugging Face, best over Wi-Fi.").arg(AppController.localAi.modelSize)
    }
    function aiOwnFilesAbout(): string {
        if (!AppController.localAi.modelHere)
            return qsTr("Its file is not there any more (%1): add it again.").arg(AppController.localAi.modelPath)
        const file = AppController.localAi.copiesFiles
                   ? qsTr("Copied into Brulion's models folder (%1); removed, the copy goes.").arg(AppController.localAi.modelSize)
                   : qsTr("Used where it is: %1. Removed here, the file stays there.").arg(AppController.localAi.modelPath)
        if (AppController.localAi.modelProjector === "")
            return file + "\n" + qsTr("It reads text only. With its vision projector (an mmproj-….gguf file of the same model) it sees pictures too.")
        return file + "\n" + qsTr("It sees pictures with its projector.")
    }
    // The user's own models: none yet, or how they are kept.
    function aiOwnModelsAbout(): string {
        if (AppController.localAi.ownModels.length === 0)
            return AppController.localAi.copiesFiles
                   ? qsTr("A GGUF file of another model (Qwen, Llama, Gemma, Phi, Mistral …), copied into Brulion. Its chat format, size and memory are read from the file; one too big for this device is refused.")
                   : qsTr("A GGUF file of another model (Qwen, Llama, Gemma, Phi, Mistral …), used where it is. Its chat format, size and memory are read from the file; one too big for this device is refused.")
        return qsTr("Choose one to use it; the models above stay as they are.")
    }

    // The AI group drawn by Atrament (settingsAtrament): what aiGroup's rows show.
    readonly property list<var> aiAboutModelButton: [{ key: "aiAboutModel", text: qsTr("About the model"), variant: "ghost" }]
    readonly property list<var> aiRemoveButton: [{ key: "aiLocalRemove", text: qsTr("Remove"), variant: "ghost" }]
    readonly property list<var> aiForgetButton: [{ key: "aiForgetKey", text: qsTr("Forget"), variant: "ghost" }]
    /// A field of the model of one's own `i` (functions of their own: a list's element read after
    /// a call does not compile).
    function aiOwnText(i: int, field: string): string {
        return "" + AppController.routeText(AppController.localAi.ownModels[i], field)
    }
    function aiOwnFlag(i: int, field: string): bool {
        return AppController.routeFlag(AppController.localAi.ownModels[i], field)
    }
    function aiProviderText(): string {
        if (root.aiLocal)
            return qsTr("A small model that runs on this device: no key, no account, and nothing you ask leaves the device. Slower and less able than Claude.")
        return AppSettings.aiProvider === "openai"
               ? qsTr("Any API that speaks OpenAI's chat format: OpenAI, OpenRouter, or Ollama and LM Studio on your own computer.")
               : qsTr("Claude by Anthropic: a key from platform.claude.com (Settings → API keys).")
    }
    function aiLicenceText(): string {
        return AppController.localAi.modelAdapted
               ? qsTr("%1 made %2 (licence: %3) and does not endorse this version, which Brulion trained further for its assistant. Downloaded only when you ask.").arg(AppController.localAi.modelBaseMaker).arg(AppController.localAi.modelBase).arg(AppController.localAi.modelLicense)
               : qsTr("%1 made it (licence: %2). Downloaded only when you ask.").arg(AppController.localAi.modelMaker).arg(AppController.localAi.modelLicense)
    }
    function aiPartnerText(): string {
        return AppSettings.aiDefaultPartner !== "" && Workspace.chats.defaultPartner === ""
               //: %1: an AI agent's or an extension's id that answers no more
               ? qsTr("“%1” is not set up on this device: the AI assistant answers until it is.").arg(AppSettings.aiDefaultPartner)
               : qsTr("Also for prompt links that name nobody and for new scheduled conversations. Each conversation can still be given to another.")
    }
    /// The AI group's rows: the assistant, the provider, then the model on this device (its files,
    /// its name or licence, models of one's own) or the API's key, model and address, then the
    /// check and the chat's settings — made from the end (a list held across a call does not
    /// compile): the head inserted before the rest.
    function aiRows(): list<var> {
        // (Plain values first; each row's object made at its call.)
        const local = root.aiLocal
        const assistantPage = root.builtinPage("asystent"), assistantSettings = root.builtinHasSettings("asystent")
        const assistantText = root.builtinText("asystent", qsTr("The AI assistant runs from its page in this notebook (%1): change its tools and instructions there. Restore puts the page in the trash, and the built-in code runs again."))
        const providerText = root.aiProviderText()
        const about = local ? root.aiLocalAbout() : ""
        const files = local ? root.aiFilesAbout() : ""
        const licence = local ? root.aiLicenceText() : ""
        const ownAbout = local ? root.aiOwnModelsAbout() : ""
        const notAdded = qsTr("Not added: %1").arg(AppController.localAi.addError)
        const ai = AppController.localAi
        const own = ai.modelOwn, here = ai.modelHere, downloading = ai.downloading, adding = ai.adding
        let rows = root.aiOwnModelRows(0)
        if (local && (adding || ai.addError !== ""))
            rows = Js.insertedAt(rows, 0, adding ? { key: "aiOwnAddingStop", kind: "button", title: ai.addText, text: qsTr("Stop"),
                                                     progress: ai.addProgress < 0 ? 0 : ai.addProgress }
                                                 : { key: "aiAddError", kind: "text", title: notAdded, tone: "danger" })
        if (local)
            rows = Js.insertedAt(rows, 0, { key: "aiAddModel", kind: "button", title: qsTr("A model of your own"), description: ownAbout,
                                            text: qsTr("Add a model file…"), icon: "file", disabled: adding })
        if (local && !own)
            rows = Js.insertedAt(rows, 0, { key: "aiLicence", kind: "button", title: qsTr("Whose model"), description: licence,
                                            text: qsTr("Licence"), variant: "ghost", extras: root.aiAboutModelButton })
        if (local && own)
            rows = Js.insertedAt(rows, 0, { key: "aiOwnName", kind: "field", title: qsTr("Name"),
                                            description: qsTr("What the settings call this model. Empty: the name its file gives."),
                                            text: ai.modelName, placeholder: "" })
        if (local && downloading)
            rows = Js.insertedAt(rows, 0, { key: "aiLocalCancel", kind: "button", title: qsTr("The model's files"), description: files,
                                            text: qsTr("Stop"), progress: ai.checking ? 0 : ai.progress })
        else if (local && own)
            rows = Js.insertedAt(rows, 0, { key: ai.modelProjector === "" ? "aiLocalPictures" : "aiLocalNoPictures", kind: "button",
                                            title: qsTr("The model's files"), description: files,
                                            text: ai.modelProjector === "" ? qsTr("Pictures…") : qsTr("No pictures"), variant: "ghost",
                                            disabled: ai.modelProjector === "" && adding, extras: root.aiRemoveButton })
        else if (local && here)
            rows = Js.insertedAt(rows, 0, { key: "aiLocalRemove", kind: "button", title: qsTr("The model's files"), description: files,
                                            text: qsTr("Remove"), variant: "ghost" })
        else if (local)
            rows = Js.insertedAt(rows, 0, { key: "aiLocalDownload", kind: "button", title: qsTr("The model's files"), description: files,
                                            text: qsTr("Download"), icon: "download", variant: "primary", disabled: ai.downloadingOther })
        if (local)
            rows = Js.insertedAt(rows, 0, { key: "aiLocalModel", kind: "choice", title: qsTr("Model"), description: about,
                                            options: ai.choices, value: ai.model })
        rows = Js.insertedAt(rows, 0, { key: "aiProvider", kind: "choice", title: qsTr("Provider"), description: providerText,
                                        options: ai.available ? root.aiProvidersWithLocal : root.aiProviders, value: AppSettings.aiProvider })
        if (AppSettings.assistantEnabled)
            rows = Js.insertedAt(rows, 0, { key: "source:asystent", kind: "button", title: qsTr("The assistant's code"), description: assistantText,
                                            text: assistantPage !== "" ? qsTr("Open") : qsTr("Edit the code"), icon: "code",
                                            extras: assistantPage !== "" ? (assistantSettings ? root.sourceBoth : root.sourceRestore)
                                                                         : (assistantSettings ? root.sourceSettings : root.noSettingRows) })
        return Js.insertedAt(rows, 0, { key: "assistantEnabled", kind: "switch", title: qsTr("AI assistant"),
                                        description: qsTr("The ✨ button: ask about your notes or ask for changes, each with your yes. Answers go into today's note."),
                                        icon: "sparkles", on: AppSettings.assistantEnabled })
    }
    /// The models of one's own from `i` on (each "Use", or "In use"), then the rows after them.
    function aiOwnModelRows(i: int): list<var> {
        if (!root.aiLocal || i >= AppController.localAi.ownModels.length)
            return root.aiTailRows()
        const id = root.aiOwnText(i, "id"), name = root.aiOwnText(i, "name"), details = root.aiOwnText(i, "details")
        const chosen = root.aiOwnFlag(i, "chosen"), here = root.aiOwnFlag(i, "here")
        const gone = qsTr("%1 — its file is not there any more.").arg(details)
        const rest = root.aiOwnModelRows(i + 1)
        return Js.insertedAt(rest, 0, chosen ? { key: "ownModel:" + id, kind: "badge", title: name, description: here ? details : gone,
                                                 text: qsTr("In use") }
                                             : { key: "ownModel:" + id, kind: "button", title: name, description: here ? details : gone,
                                                 text: qsTr("Use"), variant: "ghost" })
    }
    /// The API's key, model and address (not on this device), the check, the chat's settings.
    function aiTailRows(): list<var> {
        const local = root.aiLocal, openai = AppSettings.aiProvider === "openai", hasKey = AppSettings.hasAiKey
        const checkText = local ? qsTr("Asks the model “Say OK.”. The first answer takes longer: the model is loaded into memory.")
                                : qsTr("Asks the model “Say OK.” with these settings.")
        const partner = Workspace.chats.partnerLabel(Workspace.chats.defaultPartner)
        const partnerText = root.aiPartnerText()
        const partners = root.aiPartners.length > 1 || AppSettings.aiDefaultPartner !== ""
        const pending = Workspace.extensions.aiPending > 0
        let rows = root.noSettingRows
        if (!local)
            rows = Js.appended(rows, { key: "aiKey", kind: "field", title: qsTr("API key"),
                                       description: hasKey ? qsTr("Saved on this device. Type a new one to replace it.")
                                                           : qsTr("Not set. It is kept only on this device, never in the notebook."),
                                       text: "", placeholder: hasKey ? "••••••••" : (openai ? "sk-…" : "sk-ant-…"), password: true,
                                       extras: hasKey ? root.aiForgetButton : root.noSettingRows })
        if (!local)
            rows = Js.appended(rows, { key: "aiModel", kind: "field", title: qsTr("Model"),
                                       description: openai ? qsTr("Its name at the provider, e.g. the model you pulled into Ollama.")
                                                           : qsTr("Empty: claude-opus-5-5. Cheaper and faster: claude-haiku-5-5."),
                                       text: AppSettings.aiModel, placeholder: openai ? "llama3.2" : "claude-opus-5-5" })
        if (!local)
            rows = Js.appended(rows, { key: "aiBaseUrl", kind: "field", title: qsTr("Address"),
                                       description: AppSettings.aiUnencrypted
                                                    ? qsTr("Not encrypted: the notes sent to the AI and the key can be read on the network on the way to this address. Fine for a server at home; anywhere else use https.")
                                                    : qsTr("Empty: the provider's own. A server of your own: e.g. http://192.168.1.10:11434/v1 (Ollama)."),
                                       text: AppSettings.aiBaseUrl, placeholder: openai ? "https://api.openai.com/v1" : "https://api.anthropic.com" })
        rows = Js.appended(rows, { key: "aiTest", kind: "button", title: qsTr("Check"), description: checkText, text: qsTr("Check"),
                                   icon: "sparkles", busy: pending })
        if (partners)
            rows = Js.appended(rows, { key: "aiDefaultPartner", kind: "button", title: qsTr("New conversations answered by"),
                                       description: partnerText, text: partner, icon: "sparkles" })
        rows = Js.appended(rows, { key: "aiChatNotify", kind: "choice", title: qsTr("Notify when the AI answers"),
                                   description: qsTr("A notification when a conversation is answered, fails or asks you something — never for one on screen. A click opens it."),
                                   options: root.aiNotifyModes, value: AppSettings.aiChatNotify })
        rows = Js.appended(rows, { key: "aiQuestionAlarm", kind: "switch", title: qsTr("Ring like an alarm when the AI asks"),
                                   description: qsTr("A conversation's question — an AI agent on another computer asking while the phone is in your pocket — rings like an alarm for the alarms' ring time instead of one sound."),
                                   on: AppSettings.aiQuestionAlarm })
        rows = Js.appended(rows, { key: "aiAgentNotify", kind: "switch", title: qsTr("Let AI agents send notifications"),
                                   description: qsTr("An agent tells you what you asked it to — “let me know when it is done” — with its name in the title: at most 10 an hour from one conversation. A click opens the conversation; each is kept under Notifications."),
                                   on: AppSettings.aiAgentNotify })
        rows = Js.appended(rows, { key: "aiChatAutoArchive", kind: "choice", title: qsTr("Archive conversations untouched for"),
                                   description: qsTr("Checked every hour on this device: not the pinned ones, nor those that run, ask you something, failed, are unread or have messages waiting. A toast offers Undo."),
                                   options: root.aiAutoArchiveChoices, value: AppSettings.aiChatAutoArchive })
        return rows
    }
    /// A button of the AI group drawn by Atrament (false: not one of its).
    function clickAiSetting(key: string): bool {
        if (key === "aiLocalDownload")
            AppController.localAi.download()
        else if (key === "aiLocalCancel")
            AppController.localAi.cancelDownload()
        else if (key === "aiLocalPictures")
            projectorPicker.open()
        else if (key === "aiLocalNoPictures")
            AppController.localAi.removeProjector()
        else if (key === "aiLocalRemove")
            AppController.localAi.remove()
        else if (key === "aiLicence")
            Workspace.openUrl(AppController.localAi.modelLicenseUrl)
        else if (key === "aiAboutModel")
            Workspace.openUrl(AppController.localAi.modelPageUrl)
        else if (key === "aiAddModel")
            ownModelPicker.open()
        else if (key === "aiOwnAddingStop")
            AppController.localAi.cancelAdding()
        else if (key === "aiForgetKey")
            AppSettings.setAiKey("")
        else if (key === "aiTest")
            Workspace.extensions.testAi()
        else if (Js.startsWith(key, "ownModel:"))
            AppSettings.aiLocalModel = Js.substringFrom(key, 9)
        else
            return false
        return true
    }
    /// A field of the AI group: the key (saved, the field emptied), a model of one's own's name,
    /// the API's model and address.
    function editAiSetting(key: string, text: string): void {
        if (key === "aiKey" && text !== "" && AppSettings.setAiKey(text))
            AppController.toast(qsTr("The key is saved on this device."), "success")
        else if (key === "aiOwnName")
            AppController.localAi.renameModel(text)
        else if (key === "aiModel")
            AppSettings.aiModel = text
        else if (key === "aiBaseUrl")
            AppSettings.aiBaseUrl = text
    }
    // Settings → AI → Devices (Workspace.chats.deviceAccess): a row per device, its three scopes as
    // check boxes, Unpair after them where it is paired with this computer.
    readonly property list<var> deviceScopeOptions: [{ value: "see", text: qsTr("Sees threads") },
                                                     { value: "steer", text: qsTr("Steers them") },
                                                     { value: "start", text: qsTr("Starts threads") }]
    function devicesNote(): string {
        return Workspace.chats.devicePublishes
               ? qsTr("What your other devices may do with the threads of this one, through the computers it is paired with: see them, steer them (answer, approve, stop, write), start new ones on its agents.")
               : qsTr("The devices paired with this computer and what each may do with its threads and with those of the phones it passes on: see them, steer them (answer, approve, stop, write), start new ones on its agents.")
    }
    /// A device's connection in words (its kind is its icon: deviceIcon()), as Agenci says it.
    function deviceDescription(connection: string): string {
        switch (connection) {
        case "online": return qsTr("Online")
        case "asleep": return qsTr("Asleep")
        case "offline": return qsTr("Offline")
        case "appClosed": return qsTr("Brulion is not open there")
        }
        return qsTr("Paired")
    }
    function deviceIcon(kind: string): string {
        return kind === "phone" ? "smartphone" : kind === "browser" ? "globe" : "laptop"
    }
    /// The dot beside the connection's word: green online, ink faint else.
    function deviceDot(connection: string): color {
        return connection === "online" ? Theme.success : Theme.fgFaint
    }
    function deviceAccessText(i: int, field: string): string {
        return "" + AppController.routeText(Workspace.chats.deviceAccess[i], field)
    }
    function deviceAccessFlag(i: int, field: string): bool {
        return AppController.routeFlag(Workspace.chats.deviceAccess[i], field)
    }
    /// The check boxes of the device of `key` drawn by Atrament: each one's value "<scope> <key>" (the
    /// group's toggle names the device by it: WorkspaceChats::setDeviceScopeOf()).
    function deviceScopeChecks(key: string): list<var> {
        const see = { value: "see " + key, text: qsTr("Sees threads") }
        const steer = { value: "steer " + key, text: qsTr("Steers them") }
        const start = { value: "start " + key, text: qsTr("Starts threads") }
        return [see, steer, start]
    }
    /// The Unpair button after the device of `key` drawn by Atrament.
    function deviceUnpairButton(key: string): list<var> {
        const unpair = { key: "deviceUnpair:" + key, text: qsTr("Unpair"), variant: "danger" }
        return [unpair]
    }
    /// The scopes device `i` has (of `key`), from `from` on (of see, steer, start), as their values.
    function deviceChecked(i: int, key: string, from: int): list<var> {
        if (from >= root.deviceScopeOptions.length)
            return root.noSettingRows
        const scope = from === 0 ? "see" : from === 1 ? "steer" : "start"
        const has = root.deviceAccessFlag(i, scope)
        const rest = root.deviceChecked(i, key, from + 1)
        return has ? Js.insertedAt(rest, 0, scope + " " + key) : rest
    }
    /// The Devices group's rows from device `i` on.
    function devicesRows(i: int): list<var> {
        if (i >= Workspace.chats.deviceAccess.length)
            return root.noSettingRows
        const key = root.deviceAccessText(i, "key"), name = root.deviceAccessText(i, "name")
        const connection = root.deviceAccessText(i, "connection")
        const description = root.deviceDescription(connection)
        const icon = root.deviceIcon(root.deviceAccessText(i, "kind"))
        const dot = root.deviceDot(connection)
        const unpairs = root.deviceAccessFlag(i, "unpairs")
        const checked = root.deviceChecked(i, key, 0)
        const options = root.deviceScopeChecks(key)
        const extras = unpairs ? root.deviceUnpairButton(key) : root.noSettingRows
        const rest = root.devicesRows(i + 1)
        return Js.insertedAt(rest, 0, { key: "deviceScopes", kind: "checks", title: name, description: description,
                                        icon: icon, dot: dot, inline: true, options: options, checked: checked,
                                        extras: extras })
    }
    /// The name of the device of `key` in deviceAccess ("" none).
    function deviceNameOf(key: string): string {
        for (let i = 0; i < Workspace.chats.deviceAccess.length; ++i) {
            if (root.deviceAccessText(i, "key") === key)
                return root.deviceAccessText(i, "name")
        }
        return ""
    }
    /// Unpair asked first (the device's key and name).
    function askUnpairDevice(key: string, name: string): void {
        unpairDeviceConfirm.deviceKey = key
        unpairDeviceConfirm.subject = name
        unpairDeviceConfirm.open()
    }
    /// … of the device of an Unpair drawn by Atrament ("deviceUnpair:<key>").
    function askUnpairRow(button: string): void {
        unpairDeviceConfirm.deviceKey = Js.substringFrom(button, 13)
        unpairDeviceConfirm.subject = root.deviceNameOf(unpairDeviceConfirm.deviceKey)
        unpairDeviceConfirm.open()
    }


    // The Extensions group drawn by Atrament (settingsAtrament): what extensionsSection's first group
    // shows; a pair of fields of one QML row (the separators) two rows here.
    readonly property list<var> newCardsOptions: [{ value: 5, text: "5" }, { value: 10, text: "10" }, { value: 20, text: "20" },
                                                  { value: 30, text: "30" }, { value: 50, text: "50" }]
    readonly property list<var> retentionOptions: [{ value: 80, text: "80 %" }, { value: 85, text: "85 %" }, { value: 90, text: "90 %" },
                                                   { value: 95, text: "95 %" }]
    readonly property list<var> sourceRestore: [{ key: "restoreBuiltin", text: qsTr("Restore"), variant: "ghost" }]
    readonly property list<var> sourceSettings: [{ key: "builtinSettings", text: qsTr("Settings"), icon: "settings", variant: "ghost" }]
    readonly property list<var> sourceBoth: [
        { key: "restoreBuiltin", text: qsTr("Restore"), variant: "ghost" },
        { key: "builtinSettings", text: qsTr("Settings"), icon: "settings", variant: "ghost" }
    ]
    readonly property list<var> fsrsDefaultsButton: [{ key: "fsrsDefaults", text: qsTr("Use the defaults"), variant: "ghost",
                                                       disabled: !Workspace.isOpen || root.fsrsFitting }]
    /// A built-in extension's page of code in this notebook ("": none) and whether it has settings.
    function builtinPage(builtin: string): string {
        return Workspace.extensions.revision >= 0 ? Workspace.extensions.overridePage(builtin) : ""
    }
    function builtinHasSettings(builtin: string): bool {
        return Workspace.extensions.revision >= 0 && Workspace.extensions.settingsCount(builtin) > 0
    }
    /// Its row's words: run from its page (`pageText` with the page's title), or built in.
    function builtinText(builtin: string, pageText: string): string {
        const page = root.builtinPage(builtin)
        return page !== "" ? pageText.arg(Workspace.pageTitle(page))
                           : qsTr("Built into Brulion. Edit it as a page of this notebook: the page then runs instead.")
    }
    function flashcardsText(name: string): string {
        return "" + AppController.routeText(Workspace.config.flashcards, name)
    }
    function flashcardsFlag(name: string): bool {
        return AppController.routeFlag(Workspace.config.flashcards, name)
    }
    function flashcardsError(name: string): string {
        return "" + AppController.routeText(root.flashcardsErrors, name)
    }
    function fsrsText(): string {
        if (root.fsrsFitting)
            return qsTr("Fitting FSRS to the review log…")
        if (root.fsrsOutcome !== "")
            return root.fsrsOutcome
        return root.flashcardsText("fsrsWeights") !== ""
               ? qsTr("Cards are scheduled with parameters fitted to this notebook's reviews.")
               : qsTr("Cards are scheduled with FSRS's default parameters. Fitting them to your review log predicts when you forget better (kept in this notebook).")
    }
    function extensionsRows(): list<var> {
        // (Plain values first; each row's object made at its call.)
        const habitsPage = root.builtinPage("nawyki"), gymPage = root.builtinPage("silownia"), cardsPage = root.builtinPage("fiszki")
        const habitsSettings = root.builtinHasSettings("nawyki"), gymSettings = root.builtinHasSettings("silownia")
        const cardsSettings = root.builtinHasSettings("fiszki")
        const habitsText = root.builtinText("nawyki", qsTr("Habits run from their page in this notebook (%1): change the code there. Restore puts the page in the trash, and the built-in code runs again."))
        const gymText = root.builtinText("silownia", qsTr("The gym runs from its page in this notebook (%1): change the code there. Restore puts the page in the trash, and the built-in code runs again."))
        const cardsText = root.builtinText("fiszki", qsTr("Flashcards run from their page in this notebook (%1): change the code there. Restore puts the page in the trash, and the built-in code runs again."))
        const notebookTags = root.flashcardsText("tags")
        const single = root.flashcardsText("singleLineSeparator"), singleBoth = root.flashcardsText("singleLineReversedSeparator")
        const multi = root.flashcardsText("multilineSeparator"), multiBoth = root.flashcardsText("multilineReversedSeparator")
        const endMarker = root.flashcardsText("multilineEndMarker"), reviewTags = root.flashcardsText("reviewTags")
        const patterns = root.flashcardsText("clozePatterns"), tagsToIgnore = root.flashcardsText("tagsToIgnore")
        const noteTagsToIgnore = root.flashcardsText("noteTagsToIgnore"), foldersToIgnore = root.flashcardsText("foldersToIgnore")
        const baseEase = root.flashcardsText("baseEase"), easyBonus = root.flashcardsText("easyBonus")
        const hardFactor = root.flashcardsText("lapsesIntervalChange"), maxInterval = root.flashcardsText("maxNoteInterval")
        const highlights = root.flashcardsFlag("clozeHighlights"), bold = root.flashcardsFlag("clozeBold")
        const curly = root.flashcardsFlag("clozeCurly"), asInputs = root.flashcardsFlag("clozesAsInputs")
        const folders = root.flashcardsFlag("foldersAsDecks"), random = root.flashcardsFlag("openRandomNote")
        const balance = root.flashcardsFlag("loadBalance"), own = root.flashcardsText("fsrsWeights") !== ""
        const tagsError = root.flashcardsError("tags"), singleError = root.flashcardsError("singleLineSeparator")
        const singleBothError = root.flashcardsError("singleLineReversedSeparator"), multiError = root.flashcardsError("multilineSeparator")
        const multiBothError = root.flashcardsError("multilineReversedSeparator"), endError = root.flashcardsError("multilineEndMarker")
        const reviewError = root.flashcardsError("reviewTags"), patternsError = root.flashcardsError("clozePatterns")
        const ignoreError = root.flashcardsError("tagsToIgnore"), noteIgnoreError = root.flashcardsError("noteTagsToIgnore")
        const foldersError = root.flashcardsError("foldersToIgnore"), easeError = root.flashcardsError("baseEase")
        const bonusError = root.flashcardsError("easyBonus"), hardError = root.flashcardsError("lapsesIntervalChange")
        const maxError = root.flashcardsError("maxNoteInterval")
        const fsrs = root.fsrsText()
        const open = Workspace.isOpen
        const cards = AppSettings.flashcardsEnabled
        let rows = root.noSettingRows
        rows = Js.appended(rows, { key: "extensionsNotify", kind: "switch", title: qsTr("Let extensions send notifications"),
                                   description: qsTr("An extension tells you something with its name in the title: at most 10 an hour from one extension. Each is kept under Notifications."),
                                   icon: "bell", on: AppSettings.extensionsNotify })
        rows = Js.appended(rows, { key: "habitsEnabled", kind: "switch", title: qsTr("Habits"),
                                   description: qsTr("Daily points ticked in the journal, with streaks and a month grid."), icon: "flame",
                                   on: AppSettings.habitsEnabled })
        if (AppSettings.habitsEnabled)
            rows = Js.appended(rows, { key: "source:nawyki", kind: "button", title: qsTr("The habits' code"), description: habitsText,
                                       text: habitsPage !== "" ? qsTr("Open") : qsTr("Edit the code"), icon: "code",
                                       extras: habitsPage !== "" ? (habitsSettings ? root.sourceBoth : root.sourceRestore)
                                                                 : (habitsSettings ? root.sourceSettings : root.noSettingRows) })
        rows = Js.appended(rows, { key: "gymEnabled", kind: "switch", title: qsTr("Gym"),
                                   description: qsTr("Workouts in the journal, plans that add weight, a rest timer and your progress."),
                                   icon: "dumbbell", on: AppSettings.gymEnabled })
        if (AppSettings.gymEnabled)
            rows = Js.appended(rows, { key: "source:silownia", kind: "button", title: qsTr("The gym's code"), description: gymText,
                                       text: gymPage !== "" ? qsTr("Open") : qsTr("Edit the code"), icon: "code",
                                       extras: gymPage !== "" ? (gymSettings ? root.sourceBoth : root.sourceRestore)
                                                              : (gymSettings ? root.sourceSettings : root.noSettingRows) })
        rows = Js.appended(rows, { key: "flashcardsEnabled", kind: "switch", title: qsTr("Flashcards"),
                                   description: qsTr("Cards written in your notes (“Question::Answer”, clozes, #card), shown again just before you would forget them."),
                                   icon: "layers", on: cards })
        if (!cards)
            return rows
        rows = Js.appended(rows, { key: "flashcardsNewPerDay", kind: "choice", title: qsTr("New cards a day"),
                                   description: qsTr("How many cards never studied a session brings each day (at the end of a session you can learn more)."),
                                   options: root.newCardsOptions, value: AppSettings.flashcardsNewPerDay })
        rows = Js.appended(rows, { key: "flashcardsTypeAnswer", kind: "switch", title: qsTr("Type the answer"),
                                   description: qsTr("A field for your answer before a card's answer is shown; the review then says whether it was right. On this device."),
                                   on: AppSettings.flashcardsTypeAnswer })
        rows = Js.appended(rows, { key: "flashcardsRetention", kind: "choice", title: qsTr("Desired retention"),
                                   description: qsTr("The chance of remembering a card when it comes back: higher means more reviews."),
                                   options: root.retentionOptions, value: AppSettings.flashcardsRetention })
        rows = Js.appended(rows, { key: "flashcardsTags", kind: "field", title: qsTr("Tags of decks"),
                                   description: qsTr("A note with one of these tags (or a tag under one, #flashcards/spanish) is a deck. Kept in this notebook; one without tags uses this device's."),
                                   text: notebookTags !== "" ? notebookTags : AppSettings.flashcardsTags, placeholder: "flashcards, fiszki",
                                   error: tagsError })
        rows = Js.appended(rows, { key: "fc:singleLineSeparator", kind: "field", title: qsTr("Single-line separator"),
                                   description: qsTr("Single-line cards: the question, the separator, the answer; the longer one asks both ways. Kept in this notebook. Empty switches one off."),
                                   text: single, placeholder: "::", error: singleError })
        rows = Js.appended(rows, { key: "fc:singleLineReversedSeparator", kind: "field", title: qsTr("Single-line separator, both ways"),
                                   text: singleBoth, placeholder: ":::", error: singleBothError })
        rows = Js.appended(rows, { key: "fc:multilineSeparator", kind: "field", title: qsTr("Multi-line separator"),
                                   description: qsTr("A line that is only this text splits a multi-line card into the question above and the answer below; the second one asks both ways. Empty switches one off."),
                                   text: multi, placeholder: "?", error: multiError })
        rows = Js.appended(rows, { key: "fc:multilineReversedSeparator", kind: "field", title: qsTr("Multi-line separator, both ways"),
                                   text: multiBoth, placeholder: "??", error: multiBothError })
        rows = Js.appended(rows, { key: "fc:multilineEndMarker", kind: "field", title: qsTr("End of a multi-line card"),
                                   description: qsTr("A line that is only this text ends a multi-line card or a cloze card, so that it can hold blank lines (for example ---). Empty: a blank line ends it."),
                                   text: endMarker, placeholder: "", error: endError })
        rows = Js.appended(rows, { key: "fc:clozeHighlights", kind: "switch", title: qsTr("Clozes from ==highlights=="),
                                   description: qsTr("A line with ==an answer== (or ==1;;an answer;;a hint==) is a cloze card. Kept in this notebook."),
                                   on: highlights, disabled: !open })
        rows = Js.appended(rows, { key: "fc:clozeBold", kind: "switch", title: qsTr("Clozes from **bold text**"),
                                   description: qsTr("A line with **an answer** (or **1;;an answer;;a hint**) is a cloze card. Kept in this notebook."),
                                   on: bold, disabled: !open })
        rows = Js.appended(rows, { key: "fc:clozeCurly", kind: "switch", title: qsTr("Clozes from {{curly brackets}}"),
                                   description: qsTr("A line with {{an answer}} (or {{1;;an answer;;a hint}}) is a cloze card. Anki's {{c1::answer::hint}} always is. Kept in this notebook."),
                                   on: curly, disabled: !open })
        rows = Js.appended(rows, { key: "fc:clozesAsInputs", kind: "switch", title: qsTr("Type the words of clozes"),
                                   description: qsTr("A cloze card asks for its hidden words in a field, checked when you show the answer, as the plugin's “convert cloze patterns to inputs”. Kept in this notebook."),
                                   on: asInputs, disabled: !open })
        rows = Js.appended(rows, { key: "fc:foldersAsDecks", kind: "switch", title: qsTr("Folders as decks"),
                                   description: qsTr("Every note in a folder is read for cards, tagged or not, and its cards are in the deck of its folder (sub-folders are sub-decks), whatever their tags say. Notes outside any folder keep their tags. Kept in this notebook."),
                                   on: folders, disabled: !open })
        rows = Js.appended(rows, { key: "fc:reviewTags", kind: "field", title: qsTr("Tags of notes to review"),
                                   description: qsTr("A note with one of these tags (or a tag under one) is reviewed as a whole: its state goes into its header (sr-due, sr-interval, sr-ease), as in the Spaced Repetition plugin. Kept in this notebook; empty: #review."),
                                   text: reviewTags, placeholder: "review", error: reviewError })
        rows = Js.appended(rows, { key: "fc:clozePatterns", kind: "field", title: qsTr("Cloze patterns"),
                                   description: qsTr("One a line, as in the Spaced Repetition plugin: the text before, [123;;]answer[;;hint], the text after — for example <<[123;;]answer[;;hint]>>. Kept in this notebook."),
                                   text: patterns, placeholder: "", error: patternsError, multiline: true })
        rows = Js.appended(rows, { key: "fc:tagsToIgnore", kind: "field", title: qsTr("Tags to ignore"),
                                   description: qsTr("A note with one of these tags (or a tag under one) gives no flashcards. Kept in this notebook."),
                                   text: tagsToIgnore, placeholder: qsTr("none"), error: ignoreError })
        rows = Js.appended(rows, { key: "fc:noteTagsToIgnore", kind: "field", title: qsTr("Tags of notes not to review"),
                                   description: qsTr("A note to review with one of these tags is left out of the notes' reviews. Kept in this notebook."),
                                   text: noteTagsToIgnore, placeholder: qsTr("none"), error: noteIgnoreError })
        rows = Js.appended(rows, { key: "fc:foldersToIgnore", kind: "field", title: qsTr("Folders to ignore"),
                                   description: qsTr("Notes in these folders (paths or patterns like Archive/** separated by commas) give no flashcards and are not reviewed. Kept in this notebook."),
                                   text: foldersToIgnore, placeholder: qsTr("none"), error: foldersError })
        rows = Js.appended(rows, { key: "fc:baseEase", kind: "field", title: qsTr("Base ease of notes"),
                                   description: qsTr("A new note's ease, as in the Spaced Repetition plugin (130–1000; 250). Kept in this notebook."),
                                   text: baseEase, placeholder: "250", error: easeError })
        rows = Js.appended(rows, { key: "fc:easyBonus", kind: "field", title: qsTr("Easy bonus"),
                                   description: qsTr("How much longer a note waits after Easy than after Good (1–5; 1.3). Kept in this notebook."),
                                   text: easyBonus, placeholder: "1.3", error: bonusError })
        rows = Js.appended(rows, { key: "fc:lapsesIntervalChange", kind: "field", title: qsTr("Interval after Hard"),
                                   description: qsTr("A note's interval is multiplied by this after Hard (0.1–1; 0.5). Kept in this notebook."),
                                   text: hardFactor, placeholder: "0.5", error: hardError })
        rows = Js.appended(rows, { key: "fc:maxNoteInterval", kind: "field", title: qsTr("Longest interval of notes"),
                                   description: qsTr("In days (1–36525; a hundred years). Kept in this notebook."),
                                   text: maxInterval, placeholder: "36525", error: maxError })
        rows = Js.appended(rows, { key: "fc:openRandomNote", kind: "switch", title: qsTr("Review notes in random order"),
                                   description: qsTr("The next note to review is drawn from the due ones (then the new ones) instead of the earliest first, as the plugin's “open a random note”. Kept in this notebook."),
                                   on: random, disabled: !open })
        rows = Js.appended(rows, { key: "fc:loadBalance", kind: "switch", title: qsTr("Balance the notes' review days"),
                                   description: qsTr("A note's next review moves to the quietest day near it, as the plugin's load balancing does. Kept in this notebook."),
                                   on: balance, disabled: !open })
        rows = Js.appended(rows, { key: "fsrsFit", kind: "button", title: qsTr("Fit to my reviews"), description: fsrs, text: qsTr("Fit"),
                                   disabled: !open || root.fsrsFitting, extras: own ? root.fsrsDefaultsButton : root.noSettingRows })
        rows = Js.appended(rows, { key: "source:fiszki", kind: "button", title: qsTr("The flashcards' code"), description: cardsText,
                                   text: cardsPage !== "" ? qsTr("Open") : qsTr("Edit the code"), icon: "code",
                                   extras: cardsPage !== "" ? (cardsSettings ? root.sourceBoth : root.sourceRestore)
                                                            : (cardsSettings ? root.sourceSettings : root.noSettingRows) })
        return rows
    }
    /// A button of the Extensions group drawn by Atrament (false: not one of its): a built-in
    /// extension's code ("source:<builtin>", its Restore and Settings after it), the FSRS fit.
    function clickExtensionSetting(key: string, row: string): bool {
        if (Js.startsWith(key, "source:"))
            root.editBuiltin(Js.substringFrom(key, 7))
        else if (key === "restoreBuiltin")
            root.restoreBuiltin(Js.substringFrom(row, 7))
        else if (key === "builtinSettings")
            root.builtinSettings(Js.substringFrom(row, 7))
        else if (key === "fsrsFit")
            root.fitFlashcards()
        else if (key === "fsrsDefaults")
            root.useDefaultWeights()
        else
            return false
        return true
    }
    function builtinSettings(builtin: string): void {
        AppController.requestUiAction("extensionSettings:" + builtin)
    }
    function editBuiltin(builtin: string): void {
        const page = Workspace.extensions.overridePage(builtin)
        const path = page !== "" ? page : Workspace.extensions.editBuiltinSource(builtin)
        if (path !== "")
            AppController.openPage(path)
    }
    function restoreBuiltin(builtin: string): void {
        const restored = root.restoredText(builtin)
        if (Workspace.extensions.restoreBuiltin(builtin))
            AppController.toast(restored, "success")
    }
    function restoredText(builtin: string): string {
        switch (builtin) {
        case "nawyki": return qsTr("The built-in habits run again; their page is in the trash.")
        case "silownia": return qsTr("The built-in gym runs again; its page is in the trash.")
        case "fiszki": return qsTr("The built-in flashcards run again; their page is in the trash.")
        case "asystent": return qsTr("The built-in AI assistant runs again; its page is in the trash.")
        }
        return ""
    }
    /// FSRS fitted to this notebook's reviews (Workspace.fitFlashcards): fitting, and what came of it.
    property bool fsrsFitting: false
    property string fsrsOutcome: ""
    Connections {
        target: Workspace
        function onFlashcardsFitted(result: var, text: string): void {
            root.fsrsOutcome = text
            root.fsrsFitting = false
        }
    }
    function fitFlashcards(): void {
        root.fsrsFitting = true
        root.fsrsOutcome = ""
        Workspace.fitFlashcards(false)
    }
    function useDefaultWeights(): void {
        root.fsrsOutcome = ""
        Workspace.setConfig({ flashcards: { fsrsWeights: "" } })
    }
    /// A button of the Application section drawn by Atrament (false: not one of its).
    function clickAppSetting(key: string): bool {
        if (key === "openLog")
            AppController.navigate({ view: "logs" })
        else if (key === "about")
            AppController.requestUiAction("about")
        else if (key === "licence")
            Workspace.openUrl("https://www.gnu.org/licenses/agpl-3.0.html")
        else if (key === "sourceCode")
            Workspace.openUrl("https://github.com/janusz-bit/brulion")
        else if (key === "connectBrowsers")
            WebClipperSetup.connectBrowsers()
        else if (key === "disconnectBrowsers")
            WebClipperSetup.disconnectBrowsers()
        else if (key === "clipperHelp")
            Workspace.openUrl("https://github.com/janusz-bit/brulion/blob/main/docs/CLIPPER.md")
        else
            return false
        return true
    }
    /// What a group drawn by Atrament asks about a place in it: `reveal` {top, bottom} (the page
    /// scrolled to that row), `slot` {index, x, y} (the bottom navigation's slot: its menu of views
    /// at the pointer).
    function groupAction(action: string, args: var, group: Item): void {
        settingInfo.map = args
        const key = "" + AppController.routeText(settingInfo.map, "key")
        const text = "" + AppController.routeText(settingInfo.map, "value")
        const x = 0 + AppController.routeInt(settingInfo.map, "x", 0)
        const y = 0 + AppController.routeInt(settingInfo.map, "y", 0)
        const top = 0 + AppController.routeInt(settingInfo.map, "top", 0)
        const bottom = 0 + AppController.routeInt(settingInfo.map, "bottom", 0)
        const index = 0 + AppController.routeInt(settingInfo.map, "index", 0)
        root.clickedRow = "" + AppController.routeText(settingInfo.map, "row")
        if (action === "slot") {
            root.navSlot = index
            root.popupNavSlotMenu(group, x, y)
        } else if (action === "reveal") {
            root.revealGroupRow(group, top, bottom)
        } else if (action === "click") {
            root.clickSettingAt(key, group, x, y)
        } else if (action === "choose") {
            root.chooseSettingAt(key, text, group, x, y)
        }
    }
    /// A choice at the pointer: the sounds' modes to their section (a menu of sounds may open
    /// there), the rest as chooseSetting / setChosen.
    function chooseSettingAt(key: string, value: string, group: Item, x: int, y: int): void {
        if (key === "reminderSound" || key === "alarmSound")
            root.reminderSoundRequested(key, value, group, x, y)
        else if (!root.chooseSetting(key, value))
            root.setChosen(key)
    }
    /// The row of the extra clicked last (an extra's click tells its row).
    property string clickedRow
    /// A button at the pointer: the Reminders group's (a permission asked for, the system's
    /// notification settings, a test notification, the sounds' ringtone and sample), the rest as
    /// clickSetting.
    function clickSettingAt(key: string, group: Item, x: int, y: int): void {
        if (Js.startsWith(key, "allow:"))
            AppController.requestPermission(Js.substringFrom(key, 6))
        else if (Js.startsWith(key, "systemSettings:"))
            ReminderSounds.openSystemSettings(Js.substringFrom(key, 15))
        else if (key === "testNotification")
            AppController.sendTestNotification()
        else if (Js.startsWith(key, "chooseRingtone:") || Js.startsWith(key, "playSample:"))
            root.reminderSoundRequested(key, "", group, x, y)
        else if (key === "aiDefaultPartner")
            defaultPartnerMenu.popup(group, x, y)
        else if (Js.startsWith(key, "deviceUnpair:"))
            root.askUnpairRow(key)
        else if (!root.clickExtensionSetting(key, root.clickedRow) && !root.clickAiSetting(key))
            root.clickSetting(key)
    }
    /// The sounds' rows of the Reminders group drawn by Atrament: their section does it (its
    /// ReminderSoundSettings: modes, the menu of sounds, the sample).
    signal reminderSoundRequested(string key, string value, Item group, int x, int y)
    function popupNavSlotMenu(group: Item, x: int, y: int): void {
        navSlotMenu.popup(group, x, y)
    }

    /// Appearance's rows as SettingsAtramentGroup takes them: what appearanceSection's first group
    /// shows, its rows shown only sometimes left out on the same conditions.
    readonly property list<var> noSettingRows: []
    // The Application section drawn by Atrament (settingsAtrament): its four groups' rows, what
    // appSection's rows show (the extras lists of their own: an array literal does not compile
    // inside an object literal).
    readonly property list<var> trayClickOptions: [{ value: "window", text: qsTr("Window"), icon: "monitor" },
                                                   { value: "calendar", text: qsTr("Calendar"), icon: "calendar" }]
    readonly property list<var> openLogButton: [{ key: "openLog", text: qsTr("Open"), icon: "scroll-text" }]
    readonly property list<var> clipperHelpButton: [{ key: "clipperHelp", text: qsTr("How to install the extension"), icon: "external-link", variant: "ghost" }]
    readonly property list<var> clipperConnectedButtons: [
        { key: "disconnectBrowsers", text: qsTr("Disconnect"), variant: "ghost" },
        { key: "clipperHelp", text: qsTr("How to install the extension"), icon: "external-link", variant: "ghost" }
    ]
    function performanceRows(): list<var> {
        return [{ key: "saveMemory", kind: "switch", title: qsTr("Save memory"),
                  description: AppSettings.saveMemory
                               ? qsTr("Views, menus and dialogs not in use are let go of and made again when needed, and a while after you leave Brulion it gives back what it holds. For devices with little memory.")
                               : qsTr("Every view is built ahead and kept, also while Brulion is in the background, so switching is instant. Brulion lets go only when the system runs low on memory."),
                  icon: "gauge", on: AppSettings.saveMemory }]
    }
    /// "Start when you sign in"'s description: a separate profile, with a tray, without one.
    function startAtLoginNote(availability: string, tray: bool): string {
        if (availability === "profile")
            return qsTr("Not in a separate profile (BRULION_PROFILE): Windows starts the default one.")
        return tray ? qsTr("Brulion starts hidden in the tray, so reminders ring from the moment you sign in.")
                    : qsTr("Brulion starts after you sign in.")
    }
    function applicationRows(): list<var> {
        // (Plain values first; each row's object made at its call.)
        const tray = AppController.trayAvailable
        const autostart = "" + AppController.autostartAvailability
        const loginNote = root.startAtLoginNote(autostart, tray)
        const problems = 0 + Logs.problemCount
        const version = qsTr("Brulion %1 · %2").arg(AppController.version).arg(AppController.platform)
        let rows = root.noSettingRows
        if (AppController.isDesktop) {
            rows = Js.appended(rows, { key: "closeToTray", kind: "switch", title: qsTr("Keep running in the system tray"),
                                       description: tray ? qsTr("Closing the window keeps Brulion in the tray, so reminders still ring.")
                                                         : qsTr("No system tray was found on this desktop."),
                                       icon: "monitor", on: AppSettings.closeToTray, disabled: !tray })
            rows = Js.appended(rows, { key: "trayClick", kind: "choice", title: qsTr("Click on the tray icon"),
                                       description: qsTr("A double click always shows the window. The calendar shows the month with its tasks and reminders; it is also in the icon's menu."),
                                       options: root.trayClickOptions, value: AppSettings.trayClick, disabled: !tray })
        }
        // Windows: the Run key (src/platform/autostart.h); with a separate BRULION_PROFILE shown,
        // but disabled.
        if (autostart !== "unsupported")
            rows = Js.appended(rows, { key: "startAtLogin", kind: "switch", title: qsTr("Start when you sign in"), description: loginNote,
                                       icon: "power", on: AppController.startAtLogin, disabled: autostart !== "available" })
        // (Its problems' count as BBadge's warning before "Open".)
        if (problems > 0)
            rows = Js.appended(rows, { key: "eventLog", kind: "badge", title: qsTr("Event log"),
                                       description: qsTr("What the app and the sync did, step by step. It stays on this device; share it when something does not work."),
                                       text: "" + problems, tone: "warning", extras: root.openLogButton })
        else
            rows = Js.appended(rows, { key: "openLog", kind: "button", title: qsTr("Event log"),
                                       description: qsTr("What the app and the sync did, step by step. It stays on this device; share it when something does not work."),
                                       text: qsTr("Open"), icon: "scroll-text" })
        rows = Js.appended(rows, { key: "detailedLog", kind: "switch", title: qsTr("Detailed log"),
                                   description: qsTr("Also writes every request to the server (never note contents or passwords). Turn it on when syncing gives trouble."),
                                   icon: "scroll-text", on: Logs.detailed })
        if (AppController.updates.supported)
            rows = Js.appended(rows, { key: "checkUpdates", kind: "switch", title: qsTr("Check for new versions"),
                                       description: qsTr("Once a day Brulion asks GitHub for a newer version. Nothing about your notes is sent."),
                                       icon: "download", on: AppController.updates.enabled })
        rows = Js.appended(rows, { key: "about", kind: "button", title: qsTr("Version"), description: version,
                                   text: qsTr("About"), icon: "info", variant: "ghost" })
        rows = Js.appended(rows, { key: "licence", kind: "button", title: qsTr("Licence"),
                                   description: qsTr("Free software: GNU Affero General Public License 3.0 or later (AGPL-3.0). Icons: Lucide (ISC). Fonts: Inter, Literata, JetBrains Mono; emoji and symbols: Noto Emoji, Noto Sans Math (OFL 1.1)."),
                                   text: qsTr("Read"), icon: "external-link", variant: "ghost" })
        rows = Js.appended(rows, { key: "sourceCode", kind: "button", title: qsTr("Source code"), description: "github.com/janusz-bit/brulion",
                                   text: qsTr("Open"), icon: "external-link", variant: "ghost" })
        return rows
    }
    /// The Web Clipper's rows (src/app/shell/webclippersetup.h) from its browser `i` on: each
    /// browser (a badge when connected or broken, else its words only), then its buttons — made
    /// backwards (a list held across a call does not compile).
    function clipperRows(i: int): list<var> {
        if (i >= WebClipperSetup.browsers.length)
            return root.clipperButtonRow()
        const id = root.browserText(i, "browserId")
        const name = root.browserText(i, "browserName")
        const status = root.browserText(i, "statusText")
        const isConnected = root.browserFlag(i, "connected")
        const broken = root.browserFlag(i, "broken")
        const rest = root.clipperRows(i + 1)
        return Js.insertedAt(rest, 0, { key: "browser:" + id, kind: isConnected || broken ? "badge" : "text", title: name,
                                        description: status, text: broken ? qsTr("Broken") : qsTr("Connected"),
                                        tone: broken ? "warning" : "success" })
    }
    /// The Web Clipper's buttons: "Connect browsers" (primary until one is connected), "Disconnect",
    /// "How to install the extension".
    function clipperButtonRow(): list<var> {
        const connected = WebClipperSetup.connectedCount > 0
        return [{ key: "connectBrowsers", kind: "button", text: connected ? qsTr("Connect again") : qsTr("Connect browsers"), icon: "link",
                  variant: connected ? "secondary" : "primary", extras: connected ? root.clipperConnectedButtons : root.clipperHelpButton }]
    }
    /// A field of the Web Clipper's browser `i` (functions of their own: a list's element read
    /// after a call does not compile).
    function browserText(i: int, field: string): string {
        return "" + AppController.routeText(WebClipperSetup.browsers[i], field)
    }
    function browserFlag(i: int, field: string): bool {
        return AppController.routeFlag(WebClipperSetup.browsers[i], field)
    }
    function developerRows(): list<var> {
        return [{ key: "remoteControl", kind: "switch", title: qsTr("Allow agents to control the app (local socket)"),
                  description: qsTr("AI agents and scripts can then see and use Brulion (brulion-cli app). Any program you run could read your notes too: turn it on only while you need it."),
                  icon: "terminal", on: AppController.remoteControl.setting === true }]
    }
    /// The remote control's state under its group: its error, where it listens.
    function remoteControlStatus(): string {
        const rc = AppController.remoteControl
        if (rc.error)
            return qsTr("The socket could not be opened: %1").arg(rc.error)
        if (!rc.active)
            return ""
        return (rc.forced ? qsTr("On for this run (started with --remote-control).") + " " : "")
                + qsTr("Listening at %1").arg(rc.socket)
    }
    readonly property list<var> themeOptions: [
        { value: "system", text: qsTr("System"), icon: "monitor" },
        { value: "light", text: qsTr("Light"), icon: "sun" },
        { value: "dark", text: qsTr("Dark"), icon: "moon" }
    ]
    readonly property list<var> lightSurfaceOptions: [
        { value: "paper", text: qsTr("Paper") },
        { value: "white", text: qsTr("White", "background") }
    ]
    readonly property list<var> darkSurfaceOptions: [
        { value: "graphite", text: qsTr("Graphite", "dark background") },
        { value: "ink", text: qsTr("Ink", "dark background") },
        { value: "slate", text: qsTr("Blue-grey") },
        { value: "black", text: qsTr("Black", "background") }
    ]
    readonly property list<var> interfaceScaleOptions: [
        { value: 0, text: qsTr("Auto · %1 %").arg(Math.round(AppController.autoInterfaceScale * 100)) },
        { value: 0.9, text: qsTr("%1 %").arg(90) },
        { value: 1.0, text: qsTr("%1 %").arg(100) },
        { value: 1.15, text: qsTr("%1 %").arg(115) },
        { value: 1.25, text: qsTr("%1 %").arg(125) },
        { value: 1.5, text: qsTr("%1 %").arg(150) },
        { value: 1.75, text: qsTr("%1 %").arg(175) }
    ]
    readonly property list<var> fontScaleOptions: [
        { value: 0.9, text: qsTr("Small") },
        { value: 1.0, text: qsTr("Normal") },
        { value: 1.15, text: qsTr("Large") },
        { value: 1.3, text: qsTr("Larger") }
    ]
    readonly property list<var> densityOptions: [
        { value: "comfortable", text: qsTr("Comfortable") },
        { value: "compact", text: qsTr("Compact", "density") }
    ]
    /// The new look's outline styles (AppSettings.outlineStyle).
    readonly property list<var> outlineStyleOptions: [
        { value: "dots", text: qsTr("Dots", "outline style") },
        { value: "lines", text: qsTr("Lines", "outline style") }
    ]
    /// The interface font's row's words (the QML row's description).
    function uiFontDescription(): string {
        if (AppSettings.uiFontFamily === "")
            return qsTr("Inter, built into Brulion.")
        if (Theme.fontUi === AppSettings.uiFontFamily)
            return AppSettings.uiFontFamily
        return qsTr("%1 is not installed on this device: Inter is used.").arg(AppSettings.uiFontFamily)
    }
    /// The accent's swatches: the presets in this theme's colours (root.accents' names), then
    /// "Custom…" (its colour, or a plus while there is none: appearanceRows()).
    readonly property list<var> accentSwatches: [
        { value: "coral", label: qsTr("Coral"), colour: "" + ThemePalette.accentSwatch("coral", "", Theme.dark, root.surface, Theme.newLook) },
        { value: "red", label: qsTr("Red"), colour: "" + ThemePalette.accentSwatch("red", "", Theme.dark, root.surface, Theme.newLook) },
        { value: "blue", label: qsTr("Blue"), colour: "" + ThemePalette.accentSwatch("blue", "", Theme.dark, root.surface, Theme.newLook) },
        { value: "green", label: qsTr("Green"), colour: "" + ThemePalette.accentSwatch("green", "", Theme.dark, root.surface, Theme.newLook) },
        { value: "teal", label: qsTr("Teal"), colour: "" + ThemePalette.accentSwatch("teal", "", Theme.dark, root.surface, Theme.newLook) },
        { value: "violet", label: qsTr("Violet"), colour: "" + ThemePalette.accentSwatch("violet", "", Theme.dark, root.surface, Theme.newLook) },
        { value: "graphite", label: qsTr("Graphite"), colour: "" + ThemePalette.accentSwatch("graphite", "", Theme.dark, root.surface, Theme.newLook) }
    ]
    /// The resetLook row's click: its section asks first (appearanceSection's confirmation).
    signal resetLookRequested()
    /// The editor's font choice (sans, serif and, where fonts can be chosen, "Other…").
    readonly property list<var> editorFontOptions: root.fontChoice
                                                   ? [{ value: "sans", text: qsTr("Sans-serif") }, { value: "serif", text: qsTr("Serif") },
                                                      { value: "other", text: qsTr("Other…", "font") }]
                                                   : [{ value: "sans", text: qsTr("Sans-serif") }, { value: "serif", text: qsTr("Serif") }]
    readonly property list<var> editorFontSizeOptions: [{ value: 14, text: "14" }, { value: 16, text: "16" }, { value: 18, text: "18" },
                                                        { value: 20, text: "20" }, { value: 22, text: "22" }]
    readonly property list<var> lineSpacingOptions: [
        { value: "compact", text: qsTr("Tight", "line spacing") },
        { value: "normal", text: qsTr("Normal", "line spacing") },
        { value: "relaxed", text: qsTr("Relaxed", "line spacing") }
    ]
    readonly property list<var> editorWidthOptions: [
        { value: 600, text: qsTr("Narrow") },
        { value: 680, text: qsTr("Normal", "text width") },
        { value: 960, text: qsTr("Wide") },
        { value: 0, text: qsTr("Full") }
    ]
    /// The editor font's row's words (the QML row's description).
    function editorFontDescription(): string {
        if (AppSettings.editorFontFamily === "" || !root.fontChoice)
            return qsTr("Font of your notes: Inter (sans-serif) or Literata (serif), built into Brulion; the interface font is set in Appearance.")
        if (Theme.fontEditor === AppSettings.editorFontFamily)
            return AppSettings.editorFontFamily
        return AppSettings.editorFont === "sans"
               ? qsTr("%1 is not installed on this device: sans-serif is used.").arg(AppSettings.editorFontFamily)
               : qsTr("%1 is not installed on this device: serif is used.").arg(AppSettings.editorFontFamily)
    }
    function monoFontDescription(): string {
        if (AppSettings.editorMonoFamily === "")
            return qsTr("Code blocks, Markdown source, formulas and dates; now JetBrains Mono, built into Brulion.")
        if (Theme.fontMono === AppSettings.editorMonoFamily)
            return AppSettings.editorMonoFamily
        return qsTr("%1 is not installed on this device: JetBrains Mono is used.").arg(AppSettings.editorMonoFamily)
    }
    /// The Editor group's switches, by where they go among its rows (each the switch of AppSettings'
    /// property `key`).
    readonly property list<var> editorModeSwitches: [
        { key: "editorSourceMode", kind: "switch", title: qsTr("Open pages as Markdown source"),
          description: qsTr("Show the whole file as text instead of blocks. Ctrl+E switches for one page."), on: AppSettings.editorSourceMode },
        { key: "taskStatusHistory", kind: "switch", title: qsTr("Log task status changes"),
          description: qsTr("Each change is written with its time, and “In progress” runs the task's timer."), on: AppSettings.taskStatusHistory }
    ]
    readonly property list<var> atramentSwitches: [
        { key: "editorAtrament", kind: "switch", title: qsTr("Draw the editor with Atrament"),
          description: qsTr("Experimental: Brulion's own renderer draws pages and the journal instead of Qt."), on: AppSettings.editorAtrament },
        { key: "viewsAtrament", kind: "switch", title: qsTr("Draw the views with Atrament"),
          description: qsTr("Brulion's own renderer draws the views — the lists, the calendar, search, the chat, Code mode's files, Settings — instead of Qt. Off: Qt's views, as before."),
          on: AppSettings.viewsAtrament }
    ]
    readonly property list<var> spellCheckSwitch: [
        { key: "spellCheck", kind: "switch", title: qsTr("Check spelling"),
          description: Theme.touchUi ? qsTr("Misspelled words of the block you are editing and of the Markdown source are underlined; tap one for corrections.")
                                     : qsTr("Misspelled words of the block you are editing and of the Markdown source are underlined; right-click one for corrections."),
          on: AppSettings.spellCheck }
    ]
    readonly property list<var> laterEditorSwitches: [
        { key: "wordCountShown", kind: "switch", title: qsTr("Word count"),
          description: qsTr("Words, characters and reading time in the corner of a page (wide windows); the page's menu always shows them."),
          on: AppSettings.wordCountShown },
        { key: "focusMode", kind: "switch", title: qsTr("Focus mode"),
          description: qsTr("On a page and in the journal only the text, without side bars and toolbars. %1 or Esc leaves it.")
                       .arg(ShortcutMap.sequences["view.focus"] || qsTr("The command palette")),
          on: AppSettings.focusMode },
        { key: "readingMode", kind: "switch", title: qsTr("Reading mode"),
          description: qsTr("Pages open for reading: a tap follows links and never starts editing. %1 switches it.")
                       .arg(ShortcutMap.sequences["view.reading"] || qsTr("The command palette")),
          on: AppSettings.readingMode },
        { key: "typewriterScrolling", kind: "switch", title: qsTr("Typewriter scrolling"),
          description: qsTr("The line you are writing stays in the middle of the screen."), on: AppSettings.typewriterScrolling },
        { key: "vimMode", kind: "switch", title: qsTr("Vim keys"),
          description: qsTr("Vim's normal, insert and visual modes, for a hardware keyboard. On this device only."), on: AppSettings.vimMode },
        { key: "webPicturesShown", kind: "switch", title: qsTr("Show pictures from the internet without asking"),
          description: qsTr("Off: a picture from a web address waits for “Show”, so no site learns that you opened the note."),
          on: AppSettings.webPicturesShown },
        { key: "pictureFrames", kind: "switch", title: qsTr("Frame around pictures"),
          description: qsTr("A thin line around each picture in a note. Off: pictures sit right on the page."), on: AppSettings.pictureFrames },
        { key: "lightPictureBacking", kind: "switch", title: qsTr("Light background under pictures in a dark theme"),
          description: qsTr("Transparent pictures with dark lines (diagrams, scans) stay readable. Photos look the same."),
          on: AppSettings.lightPictureBacking },
        { key: "codeLineNumbers", kind: "switch", title: qsTr("Line numbers in code blocks"),
          description: qsTr("Each line of a code block numbered on its left. The numbers are not part of the text: copying the code leaves them out."),
          on: AppSettings.codeLineNumbers }
    ]
    /// The Editor group's rows as SettingsAtramentGroup takes them: what editorSection shows, its
    /// rows shown only sometimes left out on the same conditions (the preview stays QML, below).
    function editorRows(): list<var> {
        // (The calls first: a call in an object literal's fields does not compile.)
        const customFont = root.fontChoice && AppSettings.editorFontFamily !== ""
        const fontWords = root.editorFontDescription()
        const monoWords = root.monoFontDescription()
        const spellOn = SpellCheck.available && AppSettings.spellCheck
        const spellChoices = root.spellChoices(SpellCheck.availableLanguages)
        const spellWords = SpellCheck.languages.length === 0
                           ? qsTr("No dictionary on this device for this choice.")
                           : qsTr("Checked now: %1.").arg(root.languageNames(SpellCheck.languages))
        const dictionaryWords = SpellCheck.personalWords.length === 0
                                ? qsTr("Words you add are kept in this notebook and synced with it.")
                                : qsTr("%n word(s), kept in this notebook and synced with it.", "", SpellCheck.personalWords.length)
        const spellLanguages = AppSettings.spellLanguages === "en,pl" ? "pl,en" : AppSettings.spellLanguages
        const wholePageWords = Theme.touchUi ? qsTr("Also in the blocks you are not editing.")
                                             : qsTr("Also in the blocks you are not editing; right-click a word there for corrections.")
        const pick = { key: "editorFontPick", icon: "pencil", label: qsTr("Choose another font") }
        let rows = root.noSettingRows
        if (customFont)
            rows = Js.appended(rows, { key: "editorFont", kind: "choice", title: qsTr("Font"), description: fontWords,
                                       options: root.editorFontOptions, value: "other", extra: pick })
        else
            rows = Js.appended(rows, { key: "editorFont", kind: "choice", title: qsTr("Font"), description: fontWords,
                                       options: root.editorFontOptions, value: AppSettings.editorFont })
        if (root.fontChoice)
            rows = Js.appended(rows, { key: "monoFont", kind: "button", title: qsTr("Code font"), description: monoWords,
                                       text: qsTr("Choose…"), icon: "code" })
        rows = Js.appended(rows, { key: "editorFontSize", kind: "choice", title: qsTr("Font size"),
                                   options: root.editorFontSizeOptions, value: AppSettings.editorFontSize })
        rows = Js.appended(rows, { key: "editorLineSpacing", kind: "choice", title: qsTr("Line spacing"),
                                   options: root.lineSpacingOptions, value: AppSettings.editorLineSpacing })
        rows = Js.appended(rows, { key: "editorWidth", kind: "choice", title: qsTr("Text width"),
                                   description: qsTr("Long lines are hard to read; the editor keeps text within this width."),
                                   options: root.editorWidthOptions, value: AppSettings.editorWidth })
        rows = Js.concat(rows, root.editorModeSwitches)
        if (DeviceInfo.atrament && !AppSettings.atramentPaused)
            rows = Js.concat(rows, root.atramentSwitches)
        if (SpellCheck.available)
            rows = Js.concat(rows, root.spellCheckSwitch)
        if (spellOn) {
            rows = Js.appended(rows, { key: "spellWholePage", kind: "switch", title: qsTr("Underline in the whole page"),
                                       description: wholePageWords, on: AppSettings.spellWholePage })
            rows = Js.appended(rows, { key: "spellLanguages", kind: "choice", title: qsTr("Spelling languages"), description: spellWords,
                                       options: spellChoices, value: spellLanguages })
            rows = Js.appended(rows, { key: "spellDictionary", kind: "button", title: qsTr("Personal dictionary"),
                                       description: dictionaryWords, text: qsTr("Edit…"), icon: "book-open" })
        }
        rows = Js.concat(rows, root.laterEditorSwitches)
        return rows
    }
    /// The sidebar's sections in their order, and the bottom navigation's five views, as the
    /// Layout group drawn by Atrament takes them ({value, text, icon}).
    function sectionItems(): list<var> {
        // (The ids read before any call: a list read after one does not compile.)
        const ids = AppSettings.sidebarSections
        const count = ids.length
        const v0 = count > 0 ? ids[0] : ""
        const v1 = count > 1 ? ids[1] : ""
        const v2 = count > 2 ? ids[2] : ""
        const t0 = root.sidebarSectionTitle(v0), t1 = root.sidebarSectionTitle(v1), t2 = root.sidebarSectionTitle(v2)
        const i0 = root.sidebarSectionIcon(v0), i1 = root.sidebarSectionIcon(v1), i2 = root.sidebarSectionIcon(v2)
        let out = root.noSettingRows
        if (count > 0)
            out = Js.appended(out, { value: v0, text: t0, icon: i0 })
        if (count > 1)
            out = Js.appended(out, { value: v1, text: t1, icon: i1 })
        if (count > 2)
            out = Js.appended(out, { value: v2, text: t2, icon: i2 })
        return out
    }
    function navSlotItems(): list<var> {
        const tabs = AppSettings.bottomNavTabs
        const v0 = tabs.length > 0 ? tabs[0] : ""
        const v1 = tabs.length > 1 ? tabs[1] : ""
        const v2 = tabs.length > 2 ? tabs[2] : ""
        const v3 = tabs.length > 3 ? tabs[3] : ""
        const v4 = tabs.length > 4 ? tabs[4] : ""
        const t0 = root.viewText(v0), t1 = root.viewText(v1), t2 = root.viewText(v2), t3 = root.viewText(v3), t4 = root.viewText(v4)
        const i0 = root.viewIcon(v0), i1 = root.viewIcon(v1), i2 = root.viewIcon(v2), i3 = root.viewIcon(v3), i4 = root.viewIcon(v4)
        let out = root.noSettingRows
        out = Js.appended(out, { value: v0, text: t0, icon: i0 })
        out = Js.appended(out, { value: v1, text: t1, icon: i1 })
        out = Js.appended(out, { value: v2, text: t2, icon: i2 })
        out = Js.appended(out, { value: v3, text: t3, icon: i3 })
        out = Js.appended(out, { value: v4, text: t4, icon: i4 })
        return out
    }
    /// The Layout group's rows (appearanceSection's second group).
    /// The bottom navigation's places, by the look (the new look's phone: the pill's first four —
    /// docs/ATRAMENT.md "The shell in the new look").
    function bottomNavText(): string {
        return Theme.newLook ? qsTr("The views at the bottom of narrow windows and phones: the first four chosen here; never chosen, Journal, Tasks, Search and Agents.")
                             : qsTr("The five views at the bottom of narrow windows and phones.")
    }
    function layoutRows(): list<var> {
        const sections = root.sectionItems()
        const slots = root.navSlotItems()
        const bottomNavText = root.bottomNavText()
        const followWords = Workspace.notebookLayout !== ""
                            ? qsTr("The layout written in the notebook's settings note (a brulion-layout block) is used here, also when it changes.")
                            : qsTr("When the notebook's settings note has a layout (a brulion-layout block), it is used here, also when it changes.")
        let rows = root.noSettingRows
        rows = Js.appended(rows, { key: "layoutText", kind: "button", title: qsTr("Layout as text"),
                                   description: qsTr("The order and groups of the icon bar, the sidebar's sections, the bottom bar — written in a few lines."),
                                   text: qsTr("Edit as text…"), icon: "pencil" })
        rows = Js.appended(rows, { key: "layoutFollowsNotebook", kind: "switch", title: qsTr("Use the notebook's layout"),
                                   description: followWords, on: AppSettings.layoutFollowsNotebook })
        if (!Theme.narrow)
            rows = Js.appended(rows, { key: "tabBar", kind: "switch", title: qsTr("Show the tab bar"),
                                       description: qsTr("While two or more tabs are open. Off: switch them with Ctrl+Tab or the top bar's tab switcher."),
                                       on: AppSettings.tabBar })
        rows = Js.appended(rows, { key: "sidebarItems", kind: "checks", title: qsTr("Sidebar"),
                                   description: qsTr("Entries and sections of the sidebar (and the phone's menu)."),
                                   options: root.sidebarItems, unchecked: AppSettings.sidebarHidden })
        rows = Js.appended(rows, { key: "sidebarSections", kind: "order", title: qsTr("Order of the sections"),
                                   description: qsTr("Favorites, recent pages and the folder tree beside the views' icons, top to bottom."),
                                   items: sections })
        rows = Js.appended(rows, { key: "bottomNav", kind: "slots", title: qsTr("Bottom navigation"),
                                   description: bottomNavText, items: slots })
        if (!Theme.touchUi)
            rows = Js.appended(rows, { key: "railExpands", kind: "switch", title: qsTr("Names beside the views' icons"),
                                       description: qsTr("The rail of views at the window's edge widens with their names when the pointer rests on it. Off: the names show in tooltips."),
                                       on: AppSettings.railExpands })
        return rows
    }
    function appearanceRows(): list<var> {
        // (The calls first: a call in an object literal's fields does not compile.)
        const custom = Theme.accentName === "custom" ? Theme.customAccent : AppSettings.customAccent
        const customColour = custom !== "" ? "" + ThemePalette.accentSwatch("custom", custom, Theme.dark, root.surface, Theme.newLook) : ""
        const customLabel = qsTr("Custom…")
        const customIcon = custom !== "" ? "" : "plus"
        const accents = Js.appended(root.accentSwatches, { value: "custom", label: customLabel, colour: customColour, icon: customIcon })
        const fontScale = root.nearestFontScale()
        const fontWords = root.uiFontDescription()
        let rows = root.noSettingRows
        rows = Js.appended(rows, { key: "themeMode", kind: "choice", title: qsTr("Theme"),
                                   description: qsTr("Light like paper, dark for the evening, or following the system."),
                                   options: root.themeOptions, value: AppSettings.themeMode })
        rows = Js.appended(rows, { key: "fontScale", kind: "choice", title: qsTr("Text size"),
                                   description: qsTr("Size of all text in the app."),
                                   options: root.fontScaleOptions, value: fontScale })
        if (AppController.interfaceScaleSupported)
            rows = Js.appended(rows, { key: "interfaceScale", kind: "choice", title: qsTr("Interface size"),
                                       description: qsTr("Text, buttons and icons together. Also Ctrl+Alt+= and Ctrl+Alt+-."),
                                       options: root.interfaceScaleOptions, value: AppSettings.interfaceScale })
        rows = Js.appended(rows, { key: "accentColor", kind: "swatches", title: qsTr("Accent colour"),
                                   description: qsTr("Marks today, the current tab and highlights. Warnings and deleting stay red."),
                                   options: accents, value: Theme.accentName })
        if (AppSettings.themeMode !== "dark" && !Theme.newLook)
            rows = Js.appended(rows, { key: "lightSurface", kind: "choice", title: qsTr("Light background"),
                                       options: root.lightSurfaceOptions, value: Theme.lightSurface })
        if (AppSettings.themeMode !== "light" && !Theme.newLook)
            rows = Js.appended(rows, { key: "darkSurface", kind: "choice", title: qsTr("Dark background"),
                                       description: qsTr("Black saves power on OLED screens."),
                                       options: root.darkSurfaceOptions, value: Theme.darkSurface })
        if (Theme.newLook)
            rows = Js.appended(rows, { key: "outlineStyle", kind: "choice", title: qsTr("Outline style"),
                                       description: qsTr("Lines: bullets as rings joined by lines, like stops on a tram map."),
                                       options: root.outlineStyleOptions, value: Theme.outlineStyle })
        if (root.fontChoice)
            rows = Js.appended(rows, { key: "uiFont", kind: "button", title: qsTr("Interface font"),
                                       description: fontWords, text: qsTr("Choose…"), icon: "type" })
        if (!Theme.touchUi)
            rows = Js.appended(rows, { key: "density", kind: "choice", title: qsTr("Density"),
                                       description: qsTr("Compact fits more on the screen: smaller buttons and rows."),
                                       options: root.densityOptions, value: Theme.density })
        rows = Js.appended(rows, { key: "reducedMotion", kind: "switch", title: qsTr("Reduce motion"),
                                   description: qsTr("Turn off animations."), on: AppSettings.reducedMotion })
        // The redesign (docs/REDESIGN.md), this device's: its looks replace the backgrounds.
        rows = Js.appended(rows, { key: "newLook", kind: "switch", title: qsTr("New look"),
                                   description: qsTr("A true-black night and cool paper, with a margin beside the text that marks reminders and overdue tasks. Off: the earlier look."),
                                   on: Theme.newLook })
        rows = Js.appended(rows, { key: "resetLook", kind: "button", text: qsTr("Restore the default look…"),
                                   icon: "rotate-ccw", variant: "ghost" })
        return rows
    }

    /// Font families can be chosen (not in the browser: Qt there has only its bundled fonts).
    readonly property bool fontChoice: DeviceInfo.platform !== "wasm"
    /// The surface name of the theme in use (for the accent swatches).
    readonly property string surface: Theme.dark ? Theme.darkSurface : Theme.lightSurface
    /// Accent presets with their names ({ value, name }).
    readonly property list<var> accents: [
        { value: "coral", name: qsTr("Coral") },
        { value: "red", name: qsTr("Red") },
        { value: "blue", name: qsTr("Blue") },
        { value: "green", name: qsTr("Green") },
        { value: "teal", name: qsTr("Teal") },
        { value: "violet", name: qsTr("Violet") },
        { value: "graphite", name: qsTr("Graphite") }
    ]
    /// The sidebar's navigation entries and sections (AppSettings.sidebarItems(); { value, text }: the check boxes of the QML group and of the one drawn by Atrament).
    readonly property list<var> sidebarItems: [
        { value: "journals", text: qsTr("Journals") },
        { value: "calendar", text: qsTr("Calendar") },
        { value: "tasks", text: qsTr("Tasks") },
        { value: "habits", text: qsTr("Habits") },
        { value: "gym", text: qsTr("Gym") },
        { value: "flashcards", text: qsTr("Flashcards") },
        { value: "allPages", text: qsTr("All pages") },
        { value: "tags", text: qsTr("Tags") },
        { value: "graph", text: qsTr("Graph") },
        { value: "search", text: qsTr("Search") },
        { value: "favorites", text: qsTr("Favorites section") },
        { value: "recent", text: qsTr("Recent section") }
    ]
    /// The sidebar's page sections, whose order can change (AppSettings.sidebarSectionIds()): their
    /// names and icons (an unknown one: its id, no icon).
    function sidebarSectionTitle(id: string): string {
        switch (id) {
        case "favorites": return qsTr("Favorites")
        case "recent": return qsTr("Recent")
        case "pages": return qsTr("Pages (the folder tree)")
        }
        return id
    }
    function sidebarSectionIcon(id: string): string {
        switch (id) {
        case "favorites": return "star"
        case "recent": return "clock"
        case "pages": return "folder-tree"
        }
        return ""
    }
    /// Views the bottom navigation offers (AppSettings.bottomNavViews(); { value, text, iconName }).
    readonly property list<var> bottomNavViews: [
        { value: "journals", text: qsTr("Journal"), iconName: "book-open" },
        { value: "calendar", text: qsTr("Calendar"), iconName: "calendar" },
        { value: "search", text: qsTr("Search"), iconName: "search" },
        { value: "tasks", text: qsTr("Tasks"), iconName: "list-todo" },
        { value: "habits", text: qsTr("Habits"), iconName: "flame" },
        { value: "gym", text: qsTr("Gym"), iconName: "dumbbell" },
        { value: "flashcards", text: qsTr("Flashcards"), iconName: "layers" },
        { value: "allPages", text: qsTr("All pages"), iconName: "files" },
        { value: "tags", text: qsTr("Tags"), iconName: "tags" },
        { value: "graph", text: qsTr("Graph"), iconName: "waypoints" }
    ]
    /// The name of a spelling language ("pl", "en", "de") in the UI language.
    function languageName(code: string): string {
        return code === "pl" ? qsTr("Polish") : code === "en" ? qsTr("English") : code === "de" ? qsTr("German") : code
    }
    /// The bottom navigation's view `value`: its name (the value itself when unknown) and icon.
    function viewText(value: string): string {
        for (let i = 0; i < bottomNavViews.length; ++i) {
            if (AppController.routeText(bottomNavViews[i], "value") === value)
                return AppController.routeText(bottomNavViews[i], "text")
        }
        return value
    }
    function viewIcon(value: string): string {
        for (let i = 0; i < bottomNavViews.length; ++i) {
            if (AppController.routeText(bottomNavViews[i], "value") === value)
                return AppController.routeText(bottomNavViews[i], "iconName")
        }
        return ""
    }
    /// The text size step nearest to the current scale.
    function nearestFontScale(): real {
        const steps = [0.9, 1.0, 1.15, 1.3]
        let best = 1.0
        for (let i = 0; i < steps.length; ++i) {
            if (Math.abs(steps[i] - AppSettings.fontScale) < Math.abs(best - AppSettings.fontScale))
                best = steps[i]
        }
        return best
    }
    /// "Polish, English" of the spelling languages checked now.
    function languageNames(codes: list<string>): string {
        let out = ""
        for (let i = 0; i < codes.length; ++i) {
            const code = codes[i]
            // (Inline, not languageName(): a call here would leave the loop to the interpreter.)
            out += (i > 0 ? ", " : "") + (code === "pl" ? qsTr("Polish") : code === "en" ? qsTr("English")
                                          : code === "de" ? qsTr("German") : code)
        }
        return out
    }
    /// The spelling language choices this device has dictionaries for.
    function spellChoices(have: list<string>): list<var> {
        const pl = have.indexOf("pl") >= 0
        const en = have.indexOf("en") >= 0
        const auto = { value: "auto", text: qsTr("Automatic", "spelling languages") }
        const polish = { value: "pl", text: languageName("pl") }
        const english = { value: "en", text: languageName("en") }
        const both = { value: "pl,en", text: qsTr("Both", "spelling languages") }
        if (pl && en)
            return [auto, polish, english, both]
        if (pl)
            return [auto, polish]
        if (en)
            return [auto, english]
        return [auto]
    }
    /// The names of Obsidian settings taken over (Workspace.configFromObsidian()).
    function obsidianLabels(keys: list<string>): string {
        let out = ""
        for (let i = 0; i < keys.length; ++i) {
            const key = keys[i]
            const label = key === "journalsFolder" ? qsTr("Journal folder")
                        : key === "journalFileFormat" ? qsTr("Journal file names")
                        : key === "journalTemplate" ? qsTr("Journal template")
                        : key === "templatesFolder" ? qsTr("Templates folder")
                        : key === "attachmentsFolder" ? qsTr("Attachments folder") : key
            out += (i > 0 ? ", " : "") + label
        }
        return out
    }
    function adoptedSettings(): list<string> {
        return Workspace.configFromObsidian()
    }
    function configWarnings(): list<string> {
        return Workspace.configWarnings()
    }
    /// The file of the week's or month's note holding today ("" when unknown).
    function periodicPath(period: string): string {
        return AppController.routeText(Workspace.periodicNote(period, AppController.today(0)), "path")
    }
    /// The bottom navigation slot whose menu is open.
    property int navSlot: 0

    BFontPickerDialog {
        id: fontPicker
        /// "ui" | "editor" | "mono"
        property string target
        function openTarget(which: string): void {
            target = which
            fixedOnly = which === "mono"
            title = which === "ui" ? qsTr("Interface font") : which === "mono" ? qsTr("Code font") : qsTr("Font of notes")
            defaultLabel = which === "mono" ? qsTr("JetBrains Mono (default)") : qsTr("Inter (default)")
            defaultFamily = which === "mono" ? DeviceInfo.defaultMonoFamily : DeviceInfo.defaultUiFamily
            openFor(which === "ui" ? AppSettings.uiFontFamily : which === "mono" ? AppSettings.editorMonoFamily
                                                                                : AppSettings.editorFontFamily)
        }
        onChosen: (family) => {
            if (target === "ui")
                AppSettings.uiFontFamily = family
            else if (target === "mono")
                AppSettings.editorMonoFamily = family
            else if (family === "") {
                AppSettings.editorFontFamily = "" // the default row: sans-serif (Inter)
                AppSettings.editorFont = "sans"
            } else {
                AppSettings.editorFontFamily = family
            }
        }
    }
    // Unpairing a device (Settings → AI → Devices): asked first.
    BConfirmDialog {
        id: unpairDeviceConfirm
        objectName: "unpairDeviceConfirm"
        property string deviceKey
        title: qsTr("Unpair this device?")
        subjectIcon: "smartphone"
        message: qsTr("Its token stops working on this computer at once: it no longer sees or steers your threads here, and its agents stop. It pairs again with a code.")
        confirmText: qsTr("Unpair")
        destructive: true
        onAccepted: Workspace.chats.unpairDevice(unpairDeviceConfirm.deviceKey)
    }
    // The personal dictionary of spell checking (a device setting: AppSettings.spellingWords).
    // The layout as text: applied on Apply, what did not read listed under it (the rest applied).
    BDialog {
        id: layoutTextDialog
        objectName: "layoutTextDialog"
        property list<string> warnings
        function openWith(text: string): void {
            layoutTextArea.text = text
            layoutTextDialog.warnings = []
            layoutTextDialog.open()
        }
        title: qsTr("Layout as text")
        subtitle: qsTr("#rail(…) the icon bar, #panel(…) the sidebar's sections, #bottom(…) the bottom bar; | ends a group, -name hides one.")
        iconName: "pencil"
        acceptText: qsTr("Apply")
        // (What did not read keeps the dialog open, the rest applied; typing again lets it apply.)
        acceptEnabled: layoutTextDialog.warnings.length === 0
        initialFocusItem: layoutTextArea
        onAcceptRequested: layoutTextDialog.warnings = AppSettings.applyLayoutText(layoutTextArea.text)
        BTextArea {
            id: layoutTextArea
            objectName: "layoutTextArea"
            Layout.fillWidth: true
            Layout.preferredHeight: 160
            monospace: true
            wrapMode: TextEdit.Wrap
            accessibleName: qsTr("The layout")
            onTextChanged: if (layoutTextArea.activeFocus) layoutTextDialog.warnings = []
        }
        BText {
            Layout.fillWidth: true
            visible: layoutTextDialog.warnings.length > 0
            text: qsTr("Applied, except:") + "\n" + layoutTextDialog.warnings.join("\n")
            variant: "small"
            color: Theme.dangerText
            wrapMode: Text.Wrap
        }
    }

    BDialog {
        id: dictionaryDialog
        objectName: "spellDictionaryDialog"
        title: qsTr("Personal dictionary")
        subtitle: qsTr("Words spell checking takes as right, kept in this notebook and synced with it.")
        iconName: "book-open"
        showReject: false
        acceptText: qsTr("Close")
        initialFocusItem: newWord
        function addTyped(): void {
            const w = Js.trim(newWord.text)
            if (w !== "") {
                SpellCheck.addToDictionary(w)
                newWord.text = ""
            }
        }
        RowLayout {
            Layout.fillWidth: true
            spacing: Theme.space2
            BTextField {
                id: newWord
                objectName: "spellNewWord"
                Layout.fillWidth: true
                placeholderText: qsTr("A word to add")
                onAccepted: dictionaryDialog.addTyped()
            }
            BButton {
                objectName: "spellAddButton"
                text: qsTr("Add")
                iconName: "plus"
                enabled: Js.trim(newWord.text) !== ""
                onClicked: dictionaryDialog.addTyped()
            }
        }
        BText {
            visible: SpellCheck.personalWords.length === 0
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            color: Theme.fgMuted
            text: qsTr("No words yet. Add them here or with “Add to dictionary” in the editor's menu on an underlined word.")
        }
        Repeater {
            model: SpellCheck.personalWords
            delegate: RowLayout {
                id: wordRow
                required property string modelData
                Layout.fillWidth: true
                spacing: Theme.space2
                BText {
                    Layout.fillWidth: true
                    text: wordRow.modelData
                    elide: Text.ElideRight
                }
                BIconButton {
                    objectName: "spellRemoveWord"
                    iconName: "trash-2"
                    //: %1: a word of the personal dictionary
                    label: qsTr("Remove “%1”").arg(wordRow.modelData)
                    onClicked: SpellCheck.removeFromDictionary(wordRow.modelData)
                }
            }
        }
    }
    BAccentDialog {
        id: accentDialog
        onChosen: (color) => {
            AppSettings.customAccent = color
            AppSettings.accentColor = "custom"
        }
    }
    BMenu {
        id: navSlotMenu
        objectName: "bottomNavSlotMenu"
    }
    Instantiator {
        model: root.bottomNavViews
        delegate: BMenuItem {
            id: navChoice
            required property string value
            required text
            required iconName
            objectName: "bottomNavChoice_" + value
            checkable: true
            Binding on checked { value: AppSettings.bottomNavTabs[root.navSlot] === navChoice.value }
            onTriggered: {
                AppSettings.setBottomNavTab(root.navSlot, navChoice.value)
                // The tap toggled the item itself; the view already in the slot changes nothing
                // in AppSettings, so the binding above would not be applied again.
                checked = AppSettings.bottomNavTabs[root.navSlot] === navChoice.value
            }
        }
        onObjectAdded: (index, object) => navSlotMenu.insertItem(index, object as Item)
        onObjectRemoved: (index, object) => navSlotMenu.removeItem(object as Item)
    }

    /// What Settings → Extensions says about an extension page's state.
    function extensionStateText(state: string, message: string, line: int, commands: int, views: int, hooks: int): string {
        switch (state) {
        case "running": {
            const parts = qsTr("%n command(s)", "", commands) + ", " + qsTr("%n view(s)", "", views) + ", "
                          + qsTr("%n reaction(s)", "", hooks)
            return qsTr("Runs: %1").arg(parts) + (message !== "" ? " — " + message : "")
        }
        case "error": return line >= 0 ? qsTr("Error on line %1: %2").arg(line + 1).arg(message) : qsTr("Error: %1").arg(message)
        case "approval": return qsTr("New or changed elsewhere: read the code, then run it on this device.")
        case "off": return qsTr("Off on this device.")
        case "duplicate": return qsTr("Another page has the same name: only the first one runs.")
        case "builtinOff": return qsTr("It replaces a built-in extension that is off.")
        case "problem": return qsTr("No code: add a ```luau block.")
        case "live": return qsTr("A live version runs instead (sent by an agent).")
        default: return message
        }
    }

    // ---- Building blocks --------------------------------------------------------------------

    /// A titled group of setting rows: a card, its rows divided by hairlines. Below 600 px the
    /// card is flat (no surface, border or padding): heading, note and rows share the page's
    /// 16-px edge, and only the headings and the gap set the groups apart.
    component SettingsGroup: ColumnLayout {
        id: group
        property string heading
        property string note
        default property alias rows: cardColumn.data
        Layout.fillWidth: true
        spacing: Theme.space2

        BText {
            Layout.fillWidth: true
            visible: group.heading !== ""
            text: group.heading
            variant: "heading"
            wrapMode: Text.Wrap
            Accessible.role: Accessible.Heading
        }
        BText {
            Layout.fillWidth: true
            visible: group.note !== ""
            text: group.note
            variant: "muted"
            wrapMode: Text.Wrap
        }
        BCard {
            Layout.fillWidth: true
            Layout.topMargin: Theme.space1
            flat: Theme.compact
            padding: Theme.space5
            // Two children: the content size is the rows' (a pane sizes itself by a lone child only).
            contentWidth: cardColumn.implicitWidth
            contentHeight: cardColumn.implicitHeight
            ColumnLayout {
                id: cardColumn
                anchors.fill: parent
                // Room for the hairline between the rows: 16 / 12 px on each side of it.
                spacing: Theme.compact ? Theme.space6 : Theme.space8
            }
            ShellSettingDividers { column: cardColumn }
        }
    }

    /// A text field that saves one key of the vault config when editing finishes. Its text stays
    /// bound to the config: a change made on another device (sync) shows.
    component ConfigField: BTextField {
        id: field
        required property string key
        property string invalidText: qsTr("This value cannot be used.")
        readonly property string configText: AppController.routeText(Workspace.config, key)
        Layout.preferredWidth: Theme.compact ? -1 : 260
        Layout.fillWidth: Theme.compact
        // (A Binding: assigning the text below does not end it.)
        Binding on text { value: field.configText }
        inputMethodHints: Qt.ImhNoAutoUppercase | Qt.ImhNoPredictiveText
        function commit(value: string): void {
            errorText = Workspace.setConfig(Js.withKey({}, key, value)) ? "" : invalidText
        }
        function save(): void {
            if (text !== configText)
                commit("" + Js.trim(text))
        }
        /// Save a value picked elsewhere (a clock dialog) at once. The binding to the config
        /// shows the value (a value changed later elsewhere shows too).
        function applyValue(value: string): void {
            commit(value)
            // Typed text the pick replaces, when the config already had that value.
            if (text !== configText)
                text = configText
        }
        onEditingFinished: save()
    }

    /// A text field that saves one key of the notebook's flashcard settings (config.json
    /// "flashcards") when editing finishes; its text follows the config, as ConfigField's.
    component FlashcardsField: BTextField {
        id: fcField
        required property string key
        readonly property string configText: AppController.routeText(Workspace.config.flashcards, key)
        Layout.preferredWidth: Theme.compact ? -1 : 160
        Layout.fillWidth: Theme.compact
        enabled: Workspace.isOpen
        Binding on text { value: fcField.configText }
        inputMethodHints: Qt.ImhNoAutoUppercase | Qt.ImhNoPredictiveText
        onEditingFinished: {
            if (text !== configText)
                errorText = Workspace.setConfig({ flashcards: Js.withKey({}, key, text) }) ? "" : qsTr("This value cannot be used.")
        }
    }

    /// The Editor group's preview: a sample of the notes' font, size and line spacing, and of the
    /// code font.
    component EditorPreview: Rectangle {
        Layout.fillWidth: true
        implicitHeight: previewColumn.implicitHeight + 2 * Theme.space4
        radius: Theme.radius
        color: Theme.bgSunken
        Column {
            id: previewColumn
            anchors.fill: parent
            anchors.margins: Theme.space4
            spacing: Theme.space2
            BText {
                objectName: "editorPreview"
                width: parent.width
                text: qsTr("Zażółć gęślą jaźń — a sample of your notes in this font and size, with a second line to show the line spacing.")
                font.family: Theme.fontEditor
                font.pixelSize: Theme.textEditor // exactly as in the editor
                lineHeight: Theme.lineHeightPx(font.pixelSize, Theme.lineHeightLoose)
                wrapMode: Text.Wrap
            }
            BText {
                width: parent.width
                text: "print(\"Zażółć\")  # 0O 1lI {}[]"
                font.family: Theme.fontMono
                font.pixelSize: Theme.textSm
                color: Theme.fgMuted
                elide: Text.ElideRight
            }
        }
    }

    /// A switch row of a settings card.
    component SettingSwitch: BSwitch {
        Layout.fillWidth: true
    }

    /// Granted / not granted, with a button to ask.
    component PermissionRow: ShellSettingRow {
        id: permission
        required property string name
        readonly property bool granted: AppController.routeFlag(AppController.permissions, name)
        BBadge {
            Layout.alignment: Qt.AlignVCenter
            text: permission.granted ? qsTr("Allowed") : qsTr("Not allowed")
            variant: permission.granted ? "success" : "warning"
        }
        BButton {
            visible: !permission.granted
            size: "small"
            text: qsTr("Allow")
            onClicked: AppController.requestPermission(permission.name)
        }
    }

    /// The settings and buttons `extension` declared (brulion.settings) as ShellExtensionSettingRow
    /// takes them, while it is `shown` (none otherwise).
    function extensionSettingRows(extension: string, shown: bool): list<var> {
        return shown && Workspace.extensions.revision >= 0 ? Workspace.extensions.settingsOf(extension) : root.noSettingRows
    }

    /// A built-in extension's code as a page of the notebook (TiddlyWiki's shadow tiddlers): "Edit
    /// the code" writes it into a page, which then runs instead of the built-in code; "Restore"
    /// puts that page in the trash. `pageText` says so with the page's title (%1), `restoredText`
    /// after a restore.
    component BuiltinSourceRow: ShellSettingRow {
        id: sourceRow
        required property string builtin
        property string pageText
        property string restoredText
        readonly property string page: Workspace.extensions.revision >= 0 ? Workspace.extensions.overridePage(sourceRow.builtin) : ""
        description: sourceRow.page !== ""
                     ? sourceRow.pageText.arg(Workspace.pageTitle(sourceRow.page))
                     : qsTr("Built into Brulion. Edit it as a page of this notebook: the page then runs instead.")
        BButton {
            size: "small"
            iconName: "code"
            text: sourceRow.page !== "" ? qsTr("Open") : qsTr("Edit the code")
            onClicked: {
                const path = sourceRow.page !== "" ? sourceRow.page : Workspace.extensions.editBuiltinSource(sourceRow.builtin)
                if (path !== "")
                    AppController.openPage(path)
            }
        }
        BButton {
            visible: sourceRow.page !== ""
            size: "small"
            variant: "ghost"
            text: qsTr("Restore")
            onClicked: {
                if (Workspace.extensions.restoreBuiltin(sourceRow.builtin))
                    AppController.toast(sourceRow.restoredText, "success")
            }
        }
        // (Its own settings, brulion.settings, are the rows after it: extensionSettingRows().)
    }

    // ---- Layout -----------------------------------------------------------------------------

    RowLayout {
        anchors.fill: parent
        spacing: 0

        // Section list (wide windows).
        Rectangle {
            visible: !Theme.narrow
            Layout.fillHeight: true
            Layout.preferredWidth: 232
            color: Theme.bg

            Column {
                anchors.fill: parent
                anchors.margins: Theme.space3
                anchors.topMargin: Theme.space5
                spacing: 2

                Repeater {
                    model: root.sections
                    delegate: BListItem {
                        id: sectionItem
                        required property string key
                        required property string title
                        required iconName
                        width: parent.width
                        text: title
                        selected: root.section === key
                        selectionBar: true
                        onClicked: root.openSection(sectionItem.key)
                    }
                }
            }
            Rectangle {
                anchors.right: parent.right
                width: 1
                height: parent.height
                color: Theme.borderSubtle
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0


            Flickable {
                id: flick
                TouchFlick.enabled: true
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                contentWidth: width
                contentHeight: content.implicitHeight + 2 * margin
                boundsBehavior: Flickable.StopAtBounds
                T.ScrollBar.vertical: BScrollBar {}

                readonly property int margin: Theme.compact ? Theme.space4 : Theme.space8

                ColumnLayout {
                    id: content
                    x: flick.margin
                    y: flick.margin
                    width: Math.min(flick.width - 2 * flick.margin, 760)
                    spacing: Theme.space8

                    // The chosen section (or, on narrow windows, the list of them), from its top.
                    Loader {
                        Layout.fillWidth: true
                        sourceComponent: root.home ? settingsHome : root.sectionComponent(root.section)
                        onLoaded: flick.contentY = 0
                    }
                }
            }
        }
    }

    // The list of sections (narrow windows), drawn as the page's menu sheet (BMenu.sheet, its
    // BMenuItems): plain rows with a line icon, the notebook's row first, the groups apart by
    // a thin line — no cards, no coloured tiles.
    component HomeRow: T.AbstractButton {
        id: homeRow
        /// The row's section (its objectName), title and icon.
        property string key
        property string label
        property string iconName
        /// A muted text before the arrow ("" = none).
        property string hint
        objectName: "settingsHomeRow-" + key
        Layout.fillWidth: true
        implicitHeight: Math.max(homeRowContent.implicitHeight + topPadding + bottomPadding,
                                 Theme.touchUi ? Theme.touchTarget : 36)
        leftPadding: 10
        rightPadding: 10
        hoverEnabled: !Theme.touchUi
        Accessible.role: Accessible.Button
        Accessible.name: label
        Accessible.description: hint
        background: Rectangle {
            radius: Theme.radius
            color: homeRow.pressed ? Theme.bgPressed : homeRow.hovered ? Theme.bgHover : "transparent"
        }
        contentItem: RowLayout {
            id: homeRowContent
            spacing: 10
            BIcon {
                name: homeRow.iconName
                size: Theme.iconSize
                color: Theme.fgMuted
            }
            BText {
                Layout.fillWidth: true
                text: homeRow.label
                font.pixelSize: Theme.textControl
                elide: Text.ElideRight
            }
            BText {
                visible: homeRow.hint !== ""
                Layout.maximumWidth: homeRow.width / 2
                text: homeRow.hint
                variant: "muted"
                font.pixelSize: Theme.textSm
                elide: Text.ElideRight
            }
            BIcon {
                name: "chevron-right"
                size: Theme.iconSizeSm
                color: Theme.fgMuted
            }
        }
    }
    Component {
        id: settingsHome
        ColumnLayout {
            objectName: "settingsHome"
            spacing: 0

            // The notebook's own settings, its name beside.
            HomeRow {
                key: "vault"
                label: root.sectionTitle("vault")
                iconName: root.sectionIcon("vault")
                hint: Workspace.name
                onClicked: root.enterSection("vault")
            }

            Repeater {
                model: root.homeGroupKeys.length
                delegate: ColumnLayout {
                    id: homeGroup
                    required property int index
                    readonly property list<string> keys: Js.split(root.homeGroupKeys[homeGroup.index], ",")
                    Layout.fillWidth: true
                    spacing: 0
                    // The line between groups (as BMenuSeparator).
                    Rectangle {
                        Layout.fillWidth: true
                        Layout.topMargin: 4
                        Layout.bottomMargin: 4
                        implicitHeight: 1
                        color: Theme.border
                    }
                    Repeater {
                        model: homeGroup.keys
                        delegate: HomeRow {
                            id: homeSectionRow
                            required property string modelData
                            key: modelData
                            label: root.sectionTitle(modelData)
                            iconName: root.sectionIcon(modelData)
                            onClicked: root.enterSection(homeSectionRow.modelData)
                        }
                    }
                }
            }
        }
    }

    // ---- Sections -----------------------------------------------------------------------------

    Component {
        id: generalSection
        SettingsGroup {
            heading: qsTr("General")

            ShellSettingRow {
                title: qsTr("Language")
                description: qsTr("The language of menus and messages.")
                BSegmented {
                    accessibleName: qsTr("Language")
                    // (Each name in its own language: the languages of dates/languages.h.)
                    model: [{ value: "en", text: "English" }, { value: "pl", text: "Polski" }, { value: "de", text: "Deutsch" }]
                    currentValue: AppSettings.language
                    onActivated: (value) => AppSettings.language = value
                }
            }
            ShellSettingRow {
                title: qsTr("Intro")
                description: qsTr("Language, look and permissions, step by step. The notebook closes until the end.")
                BButton {
                    objectName: "settingsRestartIntro"
                    size: "small"
                    text: qsTr("Run the intro again")
                    iconName: "sparkles"
                    onClicked: AppController.restartIntro()
                }
            }
        }
    }

    // Drawn by Atrament (settingsAtrament): loaded by file name — it exists only where Atrament is
    // built.
    Component {
        id: generalAtramentSection
        SettingsAtramentSlot {
            settingsView: root
            heading: qsTr("General")
            rows: root.generalRows()
            // (Its self-test: ctest tst_views_qml_atrament_settings.)
            selfTestScript: "settings-atrament-selftest"
            selfTestUrl: Qt.resolvedUrl("../dev/SettingsAtramentSelfTest.qml")
        }
    }

    Component {
        id: appearanceSection
        ColumnLayout {
            spacing: Theme.space8

            // Drawn by Atrament (settingsAtrament): its rows from appearanceRows(), its actions the
            // view's ("Restore the default look…" back here: resetLookRequested, the confirmation).
            SettingsAtramentSlot {
                id: appearanceAtrament
                visible: root.settingsAtrament
                active: root.settingsAtrament
                Layout.fillWidth: true
                settingsView: root
                heading: qsTr("Appearance")
                rows: root.appearanceRows()
                // (Its self-test: ctest tst_views_qml_atrament_appearance.)
                selfTestScript: "appearance-atrament-selftest"
                selfTestUrl: Qt.resolvedUrl("../dev/SettingsAppearanceAtramentSelfTest.qml")
                Connections {
                    target: root
                    function onResetLookRequested(): void { resetLookConfirm.open() }
                }
            }
            SettingsGroup {
                objectName: "settingsAppearance"
                visible: !root.settingsAtrament
                heading: qsTr("Appearance")

                // The theme as three preview cards under its title (DESIGN.md "Theme cards": UX
                // benchmark round 4, T3 Code's previews won `theme` on looks over a segmented row).
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: Theme.space3
                    ShellSettingRow {
                        title: qsTr("Theme")
                        description: qsTr("Light like paper, dark for the evening, or following the system.")
                    }
                    BThemeCards {
                        objectName: "themeModeSetting"
                        Layout.fillWidth: true
                        value: AppSettings.themeMode
                        onActivated: (value) => AppSettings.themeMode = value
                    }
                }
                // Theme and Text size lead (UX benchmark round 7, `settings`: the New look switch
                // first was "internal jargon a user does not need first"); New look near the end.
                ShellSettingRow {
                    title: qsTr("Text size")
                    description: qsTr("Size of all text in the app.")
                    BSegmented {
                        objectName: "fontScaleSetting"
                        accessibleName: qsTr("Text size")
                        model: [
                            { value: 0.9, text: qsTr("Small") },
                            { value: 1.0, text: qsTr("Normal") },
                            { value: 1.15, text: qsTr("Large") },
                            { value: 1.3, text: qsTr("Larger") }
                        ]
                        currentValue: root.nearestFontScale()
                        onActivated: (value) => AppSettings.fontScale = value
                    }
                }
                ShellSettingRow {
                    // Desktop windows only (AppController.interfaceScaleSupported, ui/uiscale.h):
                    // the whole window larger or smaller; phones keep their sizes.
                    visible: AppController.interfaceScaleSupported
                    title: qsTr("Interface size")
                    description: qsTr("Text, buttons and icons together. Also Ctrl+Alt+= and Ctrl+Alt+-.")
                    BSegmented {
                        objectName: "interfaceScaleSetting"
                        accessibleName: qsTr("Interface size")
                        model: [
                            { value: 0, text: qsTr("Auto · %1 %").arg(Math.round(AppController.autoInterfaceScale * 100)) },
                            { value: 0.9, text: qsTr("%1 %").arg(90) },
                            { value: 1.0, text: qsTr("%1 %").arg(100) },
                            { value: 1.15, text: qsTr("%1 %").arg(115) },
                            { value: 1.25, text: qsTr("%1 %").arg(125) },
                            { value: 1.5, text: qsTr("%1 %").arg(150) },
                            { value: 1.75, text: qsTr("%1 %").arg(175) }
                        ]
                        currentValue: AppSettings.interfaceScale
                        onActivated: (value) => AppSettings.interfaceScale = value
                    }
                }
                ShellSettingRow {
                    id: accentRow
                    title: qsTr("Accent colour")
                    description: qsTr("Marks today, the current tab and highlights. Warnings and deleting stay red.")
                    Flow {
                        objectName: "accentSwatches"
                        // The presets and "Custom…" on one line (8 × 44 = 352 px fit a 412-px
                        // phone), else even lines. (Filling up to that, not a fixed width: a fixed
                        // one wider than the row widened the whole page.)
                        Layout.fillWidth: true
                        Layout.maximumWidth: accentRow.evenWrapWidth(root.accents.length + 1, Theme.touchUi ? Theme.touchTarget : 34)
                        spacing: 0
                        Repeater {
                            model: root.accents
                            delegate: BColorSwatch {
                                id: swatch
                                required property string value
                                required property string name
                                objectName: "accentSwatch_" + value
                                color: "" + ThemePalette.accentSwatch(value, "", Theme.dark, root.surface, Theme.newLook)
                                label: name
                                // Theme: the setting, or a screenshot's --accent.
                                selected: Theme.accentName === value
                                onClicked: AppSettings.accentColor = swatch.value
                            }
                        }
                        BColorSwatch {
                            objectName: "accentSwatch_custom"
                            readonly property string custom: Theme.accentName === "custom" ? Theme.customAccent
                                                                                           : AppSettings.customAccent
                            color: custom !== "" ? "" + ThemePalette.accentSwatch("custom", custom, Theme.dark, root.surface, Theme.newLook)
                                                 // (bgSunken is a black hole in the dark.)
                                                 : Theme.dark ? Theme.bgElevated2 : Theme.bgSunken
                            iconName: custom !== "" ? "" : "plus"
                            label: qsTr("Custom…")
                            selected: Theme.accentName === "custom"
                            onClicked: accentDialog.openWith(AppSettings.customAccent)
                        }
                    }
                }
                ShellSettingRow {
                    visible: AppSettings.themeMode !== "dark" && !Theme.newLook
                    title: qsTr("Light background")
                    BSegmented {
                        objectName: "lightSurfaceSetting"
                        accessibleName: qsTr("Light background")
                        model: [
                            { value: "paper", text: qsTr("Paper") },
                            { value: "white", text: qsTr("White", "background") }
                        ]
                        currentValue: Theme.lightSurface
                        onActivated: (value) => AppSettings.lightSurface = value
                    }
                }
                ShellSettingRow {
                    visible: AppSettings.themeMode !== "light" && !Theme.newLook
                    title: qsTr("Dark background")
                    description: qsTr("Black saves power on OLED screens.")
                    BSegmented {
                        objectName: "darkSurfaceSetting"
                        accessibleName: qsTr("Dark background")
                        model: [
                            { value: "graphite", text: qsTr("Graphite", "dark background") },
                            { value: "ink", text: qsTr("Ink", "dark background") },
                            { value: "slate", text: qsTr("Blue-grey") },
                            { value: "black", text: qsTr("Black", "background") }
                        ]
                        currentValue: Theme.darkSurface
                        onActivated: (value) => AppSettings.darkSurface = value
                    }
                }
                ShellSettingRow {
                    visible: Theme.newLook
                    title: qsTr("Outline style")
                    description: qsTr("Lines: bullets as rings joined by lines, like stops on a tram map.")
                    BSegmented {
                        objectName: "outlineStyleSetting"
                        accessibleName: qsTr("Outline style")
                        model: root.outlineStyleOptions
                        currentValue: Theme.outlineStyle
                        onActivated: (value) => AppSettings.outlineStyle = value
                    }
                }
                ShellSettingRow {
                    visible: root.fontChoice
                    title: qsTr("Interface font")
                    description: AppSettings.uiFontFamily === "" ? qsTr("Inter, built into Brulion.")
                                 : Theme.fontUi === AppSettings.uiFontFamily ? AppSettings.uiFontFamily
                                 : qsTr("%1 is not installed on this device: Inter is used.").arg(AppSettings.uiFontFamily)
                    BButton {
                        objectName: "uiFontButton"
                        size: "small"
                        text: qsTr("Choose…")
                        iconName: "type"
                        onClicked: fontPicker.openTarget("ui")
                    }
                }
                ShellSettingRow {
                    // Touch UIs keep their 44 px targets.
                    visible: !Theme.touchUi
                    title: qsTr("Density")
                    description: qsTr("Compact fits more on the screen: smaller buttons and rows.")
                    BSegmented {
                        objectName: "densitySetting"
                        accessibleName: qsTr("Density")
                        model: [
                            { value: "comfortable", text: qsTr("Comfortable") },
                            { value: "compact", text: qsTr("Compact", "density") }
                        ]
                        currentValue: Theme.density
                        onActivated: (value) => AppSettings.density = value
                    }
                }
                SettingSwitch {
                    text: qsTr("Reduce motion")
                    description: qsTr("Turn off animations.")
                    checked: AppSettings.reducedMotion
                    onToggled: AppSettings.reducedMotion = checked
                }
                // The redesign (docs/REDESIGN.md), this device's: its looks replace the
                // backgrounds. Near the end: not what a user needs first (round 7).
                SettingSwitch {
                    objectName: "newLookSetting"
                    text: qsTr("New look")
                    description: qsTr("A true-black night and cool paper, with a margin beside the text that marks reminders and overdue tasks. Off: the earlier look.")
                    checked: Theme.newLook
                    onToggled: AppSettings.newLook = checked
                }
                // The end of the card whose settings it restores (and the editor's look), asked
                // first: no undo.
                BButton {
                    objectName: "resetAppearance"
                    size: "small"
                    variant: "ghost"
                    iconName: "rotate-ccw"
                    text: qsTr("Restore the default look…")
                    onClicked: resetLookConfirm.open()
                }
            }
            // What AppSettings.resetAppearance() restores, and what it leaves.
            BConfirmDialog {
                id: resetLookConfirm
                objectName: "resetLookConfirm"
                title: qsTr("Restore the default look?")
                message: qsTr("The accent colour, backgrounds, text size, interface font and density, and the editor's fonts, font size and line spacing go back to their defaults. The theme, the layout and the text width stay.")
                confirmText: qsTr("Restore")
                onAccepted: AppSettings.resetAppearance()
            }
            // The notebook's theme pages (qml/shell/ShellThemePages: ThemePages).
            ShellThemePages {}

            // The Layout group drawn by Atrament (settingsAtrament): its rows from layoutRows().
            SettingsAtramentSlot {
                visible: root.settingsAtrament
                active: root.settingsAtrament
                Layout.fillWidth: true
                settingsView: root
                heading: qsTr("Layout")
                note: qsTr("What the sidebar and the phone's navigation show. Hidden views stay in the command palette and their shortcuts.")
                rows: root.layoutRows()
                // (Its self-test: ctest tst_views_qml_atrament_layout.)
                selfTestScript: "layout-atrament-selftest"
                selfTestUrl: Qt.resolvedUrl("../dev/SettingsLayoutAtramentSelfTest.qml")
            }
            SettingsGroup {
                objectName: "settingsLayout"
                visible: !root.settingsAtrament
                heading: qsTr("Layout")
                note: qsTr("What the sidebar and the phone's navigation show. Hidden views stay in the command palette and their shortcuts.")

                // The same layout as text (docs/NOTEBOOK-SETTINGS.md "The layout language").
                ShellSettingRow {
                    title: qsTr("Layout as text")
                    description: qsTr("The order and groups of the icon bar, the sidebar's sections, the bottom bar — written in a few lines.")
                    BButton {
                        objectName: "layoutTextButton"
                        text: qsTr("Edit as text…")
                        iconName: "pencil"
                        size: "small"
                        onClicked: layoutTextDialog.openWith(AppSettings.layoutText())
                    }
                }
                SettingSwitch {
                    objectName: "layoutFollowsNotebookSetting"
                    text: qsTr("Use the notebook's layout")
                    description: Workspace.notebookLayout !== ""
                                 ? qsTr("The layout written in the notebook's settings note (a brulion-layout block) is used here, also when it changes.")
                                 : qsTr("When the notebook's settings note has a layout (a brulion-layout block), it is used here, also when it changes.")
                    checked: AppSettings.layoutFollowsNotebook
                    onToggled: AppSettings.layoutFollowsNotebook = checked
                }
                SettingSwitch {
                    objectName: "tabBarSetting"
                    visible: !Theme.narrow
                    text: qsTr("Show the tab bar")
                    description: qsTr("While two or more tabs are open. Off: switch them with Ctrl+Tab or the top bar's tab switcher.")
                    checked: AppSettings.tabBar
                    onToggled: AppSettings.tabBar = checked
                }
                ShellSettingRow {
                    title: qsTr("Sidebar")
                    description: qsTr("Entries and sections of the sidebar (and the phone's menu).")
                }
                Flow {
                    Layout.fillWidth: true
                    spacing: Theme.space2
                    Repeater {
                        model: root.sidebarItems
                        delegate: BCheckBox {
                            id: sidebarItem
                            required property string value
                            required text
                            objectName: "sidebarItem_" + value
                            width: Theme.compact ? parent.width : (parent.width - Theme.space2) / 2
                            checked: AppSettings.sidebarHidden.indexOf(value) < 0
                            onToggled: AppSettings.setSidebarItemShown(sidebarItem.value, checked)
                        }
                    }
                }
                ShellSettingRow {
                    title: qsTr("Order of the sections")
                    description: qsTr("Favorites, recent pages and the folder tree beside the views' icons, top to bottom.")
                }
                Column {
                    objectName: "sidebarSectionOrder"
                    Layout.fillWidth: true
                    spacing: Theme.space1
                    Repeater {
                        model: AppSettings.sidebarSections
                        delegate: Rectangle {
                            id: sectionRow
                            required property string modelData
                            required property int index
                            readonly property string sectionTitle: root.sidebarSectionTitle(modelData)
                            readonly property string sectionIcon: root.sidebarSectionIcon(modelData)
                            objectName: "sidebarSection_" + modelData
                            width: Math.min(parent.width, 420)
                            height: Theme.touchUi ? Theme.touchTarget + 4 : Theme.controlHeight + 4
                            radius: Theme.radius
                            color: Theme.bgSunken
                            border.width: 1
                            border.color: Theme.borderSubtle
                            Accessible.role: Accessible.ListItem
                            Accessible.name: qsTr("%1. %2").arg(index + 1).arg(sectionTitle)
                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: Theme.space3
                                anchors.rightMargin: Theme.space1
                                spacing: Theme.space2
                                BText {
                                    text: "" + (sectionRow.index + 1)
                                    color: Theme.fgFaint
                                    variant: "small"
                                    Accessible.ignored: true
                                }
                                BIcon {
                                    name: sectionRow.sectionIcon
                                    size: Theme.iconSizeSm
                                    color: Theme.fgMuted
                                }
                                BText {
                                    Layout.fillWidth: true
                                    text: sectionRow.sectionTitle
                                    elide: Text.ElideRight
                                    Accessible.ignored: true
                                }
                                BIconButton {
                                    objectName: "sidebarSectionUp_" + sectionRow.modelData
                                    iconName: "chevron-up"
                                    label: qsTr("Move %1 up").arg(sectionRow.sectionTitle)
                                    size: "small"
                                    enabled: sectionRow.index > 0
                                    onClicked: AppSettings.moveSidebarSection(sectionRow.modelData, -1)
                                }
                                BIconButton {
                                    objectName: "sidebarSectionDown_" + sectionRow.modelData
                                    iconName: "chevron-down"
                                    label: qsTr("Move %1 down").arg(sectionRow.sectionTitle)
                                    size: "small"
                                    enabled: sectionRow.index < AppSettings.sidebarSections.length - 1
                                    onClicked: AppSettings.moveSidebarSection(sectionRow.modelData, 1)
                                }
                            }
                        }
                    }
                }
                ShellSettingRow {
                    title: qsTr("Bottom navigation")
                    description: root.bottomNavText()
                }
                GridLayout {
                    objectName: "bottomNavSlots"
                    Layout.fillWidth: true
                    columns: Theme.compact ? 3 : 5
                    columnSpacing: Theme.space2
                    rowSpacing: Theme.space2
                    Repeater {
                        model: 5
                        delegate: BButton {
                            id: slotButton
                            required property int index
                            readonly property string view: index < AppSettings.bottomNavTabs.length ? AppSettings.bottomNavTabs[index] : ""
                            objectName: "bottomNavSlot_" + index
                            Layout.fillWidth: true
                            Layout.preferredWidth: 1 // equal widths
                            size: "small"
                            iconName: root.viewIcon(view)
                            text: root.viewText(view)
                            Accessible.name: qsTr("Button %1: %2").arg(index + 1).arg(root.viewText(view))
                            onClicked: {
                                root.navSlot = index
                                navSlotMenu.popup(slotButton, 0, slotButton.height)
                            }
                        }
                    }
                }
                SettingSwitch {
                    objectName: "railExpandsSetting"
                    visible: !Theme.touchUi
                    text: qsTr("Names beside the views' icons")
                    description: qsTr("The rail of views at the window's edge widens with their names when the pointer rests on it. Off: the names show in tooltips.")
                    checked: AppSettings.railExpands
                    onToggled: AppSettings.railExpands = checked
                }
            }
        }
    }

    Component {
        id: editorSection
        SettingsGroup {
            heading: qsTr("Editor")

            ShellSettingRow {
                objectName: "editorFontRow"
                title: qsTr("Font")
                // A missing family: Theme.fontEditor falls back to the serif / sans-serif choice.
                description: AppSettings.editorFontFamily === "" || !root.fontChoice
                             ? qsTr("Font of your notes: Inter (sans-serif) or Literata (serif), built into Brulion; the interface font is set in Appearance.")
                             : Theme.fontEditor === AppSettings.editorFontFamily ? AppSettings.editorFontFamily
                             : AppSettings.editorFont === "sans"
                             ? qsTr("%1 is not installed on this device: sans-serif is used.").arg(AppSettings.editorFontFamily)
                             : qsTr("%1 is not installed on this device: serif is used.").arg(AppSettings.editorFontFamily)
                BSegmented {
                    objectName: "editorFontSetting"
                    // "Other…" only opens the picker, which can be cancelled.
                    controlled: true
                    accessibleName: qsTr("Font")
                    model: root.fontChoice
                           ? [{ value: "sans", text: qsTr("Sans-serif") }, { value: "serif", text: qsTr("Serif") },
                              { value: "other", text: qsTr("Other…", "font") }]
                           : [{ value: "sans", text: qsTr("Sans-serif") }, { value: "serif", text: qsTr("Serif") }]
                    currentValue: root.fontChoice && AppSettings.editorFontFamily !== "" ? "other" : AppSettings.editorFont
                    onActivated: (value) => {
                        if (value === "other") {
                            fontPicker.openTarget("editor")
                        } else {
                            AppSettings.editorFontFamily = ""
                            AppSettings.editorFont = value
                        }
                    }
                }
                BIconButton {
                    visible: root.fontChoice && AppSettings.editorFontFamily !== ""
                    iconName: "pencil"
                    label: qsTr("Choose another font")
                    onClicked: fontPicker.openTarget("editor")
                }
            }
            ShellSettingRow {
                visible: root.fontChoice
                title: qsTr("Code font")
                description: AppSettings.editorMonoFamily === "" ? qsTr("Code blocks, Markdown source, formulas and dates; now JetBrains Mono, built into Brulion.")
                             : Theme.fontMono === AppSettings.editorMonoFamily ? AppSettings.editorMonoFamily
                             : qsTr("%1 is not installed on this device: JetBrains Mono is used.").arg(AppSettings.editorMonoFamily)
                BButton {
                    objectName: "monoFontButton"
                    size: "small"
                    text: qsTr("Choose…")
                    iconName: "code"
                    onClicked: fontPicker.openTarget("mono")
                }
            }
            ShellSettingRow {
                title: qsTr("Font size")
                BSegmented {
                    accessibleName: qsTr("Font size")
                    model: [{ value: 14, text: "14" }, { value: 16, text: "16" }, { value: 18, text: "18" },
                            { value: 20, text: "20" }, { value: 22, text: "22" }]
                    currentValue: AppSettings.editorFontSize
                    onActivated: (value) => AppSettings.editorFontSize = value
                }
            }
            ShellSettingRow {
                title: qsTr("Line spacing")
                BSegmented {
                    objectName: "lineSpacingSetting"
                    accessibleName: qsTr("Line spacing")
                    model: [
                        { value: "compact", text: qsTr("Tight", "line spacing") },
                        { value: "normal", text: qsTr("Normal", "line spacing") },
                        { value: "relaxed", text: qsTr("Relaxed", "line spacing") }
                    ]
                    currentValue: AppSettings.editorLineSpacing
                    onActivated: (value) => AppSettings.editorLineSpacing = value
                }
            }
            ShellSettingRow {
                title: qsTr("Text width")
                description: qsTr("Long lines are hard to read; the editor keeps text within this width.")
                BSegmented {
                    objectName: "editorWidthSetting"
                    accessibleName: qsTr("Text width")
                    model: [
                        { value: 600, text: qsTr("Narrow") },
                        { value: 680, text: qsTr("Normal", "text width") },
                        { value: 960, text: qsTr("Wide") },
                        { value: 0, text: qsTr("Full") }
                    ]
                    currentValue: AppSettings.editorWidth
                    onActivated: (value) => AppSettings.editorWidth = value
                }
            }
            SettingSwitch {
                text: qsTr("Open pages as Markdown source")
                description: qsTr("Show the whole file as text instead of blocks. Ctrl+E switches for one page.")
                checked: AppSettings.editorSourceMode
                onToggled: AppSettings.editorSourceMode = checked
            }
            // Task status history in the task's :LOGBOOK: (docs/SYNTAX.md §5; default off).
            SettingSwitch {
                objectName: "settingsTaskStatusHistory"
                text: qsTr("Log task status changes")
                description: qsTr("Each change is written with its time, and “In progress” runs the task's timer.")
                checked: AppSettings.taskStatusHistory
                onToggled: AppSettings.taskStatusHistory = checked
            }
            // Experimental: pages drawn by Atrament, Brulion's own UI framework (docs/ATRAMENT.md
            // "The block editor in Atrament (M2)"), where it is built.
            SettingSwitch {
                objectName: "settingsEditorAtrament"
                visible: DeviceInfo.atrament && !AppSettings.atramentPaused
                text: qsTr("Draw the editor with Atrament")
                description: qsTr("Experimental: Brulion's own renderer draws pages and the journal instead of Qt.")
                checked: AppSettings.editorAtrament
                onToggled: AppSettings.editorAtrament = checked
            }
            // The views drawn by Atrament (docs/ATRAMENT.md "The views in Atrament (M3)"; on by
            // default since 2026-11-30).
            SettingSwitch {
                objectName: "settingsViewsAtrament"
                visible: DeviceInfo.atrament && !AppSettings.atramentPaused
                text: qsTr("Draw the views with Atrament")
                description: qsTr("Brulion's own renderer draws the views — the lists, the calendar, search, the chat, Code mode's files, Settings — instead of Qt. Off: Qt's views, as before.")
                checked: AppSettings.viewsAtrament
                onToggled: AppSettings.viewsAtrament = checked
            }
            // Spell checking (docs/UI.md "Spell checking"): only where this device can check.
            SettingSwitch {
                objectName: "settingsSpellCheck"
                visible: SpellCheck.available
                text: qsTr("Check spelling")
                description: Theme.touchUi
                             ? qsTr("Misspelled words of the block you are editing and of the Markdown source are underlined; tap one for corrections.")
                             : qsTr("Misspelled words of the block you are editing and of the Markdown source are underlined; right-click one for corrections.")
                checked: AppSettings.spellCheck
                onToggled: AppSettings.spellCheck = checked
            }
            SettingSwitch {
                objectName: "settingsSpellWholePage"
                visible: SpellCheck.available && AppSettings.spellCheck
                text: qsTr("Underline in the whole page")
                description: Theme.touchUi
                             ? qsTr("Also in the blocks you are not editing.")
                             : qsTr("Also in the blocks you are not editing; right-click a word there for corrections.")
                checked: AppSettings.spellWholePage
                onToggled: AppSettings.spellWholePage = checked
            }
            ShellSettingRow {
                objectName: "spellLanguagesRow"
                visible: SpellCheck.available && AppSettings.spellCheck
                title: qsTr("Spelling languages")
                description: SpellCheck.languages.length === 0
                             ? qsTr("No dictionary on this device for this choice.")
                             : qsTr("Checked now: %1.").arg(root.languageNames(SpellCheck.languages))
                BSegmented {
                    objectName: "spellLanguagesSetting"
                    accessibleName: qsTr("Spelling languages")
                    model: root.spellChoices(SpellCheck.availableLanguages)
                    currentValue: AppSettings.spellLanguages === "en,pl" ? "pl,en" : AppSettings.spellLanguages
                    onActivated: (value) => AppSettings.spellLanguages = value
                }
            }
            ShellSettingRow {
                objectName: "spellDictionaryRow"
                visible: SpellCheck.available && AppSettings.spellCheck
                title: qsTr("Personal dictionary")
                description: SpellCheck.personalWords.length === 0
                             ? qsTr("Words you add are kept in this notebook and synced with it.")
                             : qsTr("%n word(s), kept in this notebook and synced with it.", "", SpellCheck.personalWords.length)
                BButton {
                    objectName: "spellDictionaryButton"
                    size: "small"
                    text: qsTr("Edit…")
                    iconName: "book-open"
                    onClicked: dictionaryDialog.open()
                }
            }
            SettingSwitch {
                objectName: "settingsWordCount"
                text: qsTr("Word count")
                description: qsTr("Words, characters and reading time in the corner of a page (wide windows); the page's menu always shows them.")
                checked: AppSettings.wordCountShown
                onToggled: AppSettings.wordCountShown = checked
            }
            SettingSwitch {
                objectName: "settingsFocusMode"
                text: qsTr("Focus mode")
                description: qsTr("On a page and in the journal only the text, without side bars and toolbars. %1 or Esc leaves it.")
                             .arg(ShortcutMap.sequences["view.focus"] || qsTr("The command palette"))
                checked: AppSettings.focusMode
                onToggled: AppSettings.focusMode = checked
            }
            SettingSwitch {
                objectName: "settingsReadingMode"
                text: qsTr("Reading mode")
                description: qsTr("Pages open for reading: a tap follows links and never starts editing. %1 switches it.")
                             .arg(ShortcutMap.sequences["view.reading"] || qsTr("The command palette"))
                checked: AppSettings.readingMode
                onToggled: AppSettings.readingMode = checked
            }
            SettingSwitch {
                objectName: "settingsTypewriter"
                text: qsTr("Typewriter scrolling")
                description: qsTr("The line you are writing stays in the middle of the screen.")
                checked: AppSettings.typewriterScrolling
                onToggled: AppSettings.typewriterScrolling = checked
            }
            SettingSwitch {
                objectName: "settingsVimMode"
                text: qsTr("Vim keys")
                description: qsTr("Vim's normal, insert and visual modes, for a hardware keyboard. On this device only.")
                checked: AppSettings.vimMode
                onToggled: AppSettings.vimMode = checked
            }
            SettingSwitch {
                objectName: "settingsWebPictures"
                text: qsTr("Show pictures from the internet without asking")
                description: qsTr("Off: a picture from a web address waits for “Show”, so no site learns that you opened the note.")
                checked: AppSettings.webPicturesShown
                onToggled: AppSettings.webPicturesShown = checked
            }
            SettingSwitch {
                objectName: "settingsPictureFrames"
                text: qsTr("Frame around pictures")
                description: qsTr("A thin line around each picture in a note. Off: pictures sit right on the page.")
                checked: AppSettings.pictureFrames
                onToggled: AppSettings.pictureFrames = checked
            }
            SettingSwitch {
                objectName: "settingsLightPictureBacking"
                text: qsTr("Light background under pictures in a dark theme")
                description: qsTr("Transparent pictures with dark lines (diagrams, scans) stay readable. Photos look the same.")
                checked: AppSettings.lightPictureBacking
                onToggled: AppSettings.lightPictureBacking = checked
            }
            SettingSwitch {
                objectName: "settingsCodeLineNumbers"
                text: qsTr("Line numbers in code blocks")
                description: qsTr("Each line of a code block numbered on its left. The numbers are not part of the text: copying the code leaves them out.")
                checked: AppSettings.codeLineNumbers
                onToggled: AppSettings.codeLineNumbers = checked
            }
            // Preview.
            EditorPreview {}
        }
    }

    // Drawn by Atrament (settingsAtrament): the Editor group's rows from editorRows(), the preview
    // (QML) under its card.
    Component {
        id: editorAtramentSection
        ColumnLayout {
            spacing: Theme.space4
            SettingsAtramentSlot {
                Layout.fillWidth: true
                settingsView: root
                heading: qsTr("Editor")
                rows: root.editorRows()
                // (Its self-test: ctest tst_views_qml_atrament_editor_settings.)
                selfTestScript: "editor-settings-atrament-selftest"
                selfTestUrl: Qt.resolvedUrl("../dev/SettingsEditorAtramentSelfTest.qml")
            }
            EditorPreview {}
        }
    }

    Component {
        id: vaultSection
        SettingsGroup {
            heading: qsTr("Notebook")
            note: qsTr("These settings travel with the notebook to all your devices.")

            ShellSettingRow {
                title: Workspace.name
                description: Workspace.rootPath
                BButton {
                    text: qsTr("Open another…")
                    iconName: "folder-open"
                    size: "small"
                    onClicked: AppController.closeVault()
                }
            }
            // This device's (AppSettings), never .brulion/config.json: a sync peer must not be able
            // to switch it on (Vault::setFollowsOutsideLinks; docs/UI.md, the settings view).
            SettingSwitch {
                objectName: "settingsFollowOutsideLinks"
                text: qsTr("Follow links to folders outside the notebook")
                description: qsTr("On this device only. The files of a linked folder are listed, synced and editable here.")
                checked: AppSettings.followsOutsideLinks
                onToggled: AppSettings.followsOutsideLinks = checked
            }
            ShellSettingRow {
                title: qsTr("Default mode of new pages")
                description: qsTr("For pages that do not choose a mode themselves. The new-page dialog starts with it.")
                BSegmented {
                    objectName: "pageModeSetting"
                    accessibleName: qsTr("Default mode of new pages")
                    model: [
                        { value: "document", text: qsTr("Document"), icon: "file-text" },
                        { value: "outline", text: qsTr("Outline"), icon: "list" }
                    ]
                    currentValue: Workspace.config.pageMode
                    onActivated: (value) => Workspace.setConfig({ pageMode: value })
                }
            }
            ShellSettingRow {
                title: qsTr("Journal mode")
                description: qsTr("Daily notes as an outline (like Logseq) or as documents. A day switched on its own keeps its mode.")
                BSegmented {
                    objectName: "journalModeSetting"
                    accessibleName: qsTr("Journal mode")
                    // The same order as the row above (and the new-page dialog): the two choices
                    // line up, whichever is selected.
                    model: [
                        { value: "document", text: qsTr("Document"), icon: "file-text" },
                        { value: "outline", text: qsTr("Outline"), icon: "list" }
                    ]
                    currentValue: Workspace.config.journalMode
                    onActivated: (value) => Workspace.setConfig({ journalMode: value })
                }
            }
            // The settings in a note (docs/NOTEBOOK-SETTINGS.md): made from these, or opened.
            ShellSettingRow {
                objectName: "settingsNoteRow"
                title: qsTr("Settings in a note")
                description: Workspace.settingsNote !== ""
                             ? qsTr("These settings are kept in the note “%1” too: edit them there, with your own comments, or here.").arg(Workspace.settingsNote)
                             : qsTr("Keep these settings in a note of the notebook — edited like any page, in its history, synced with it. Older versions of Brulion keep reading them.")
                BButton {
                    objectName: "settingsNoteButton"
                    text: Workspace.settingsNote !== "" ? qsTr("Open the note") : qsTr("Move into a note")
                    iconName: Workspace.settingsNote !== "" ? "file-text" : "file-input"
                    size: "small"
                    onClicked: {
                        const path = Workspace.settingsNote !== "" ? Workspace.settingsNote : Workspace.moveSettingsToNote()
                        if (path !== "")
                            AppController.navigate({ view: "page", path: path })
                    }
                }
            }
            // An Obsidian vault without .brulion/config.json: the settings below come from its
            // .obsidian/ folder (in memory) until a setting here is changed or they are saved.
            ShellSettingRow {
                id: obsidianRow
                objectName: "obsidianSettingsRow"
                // (config: re-read when Obsidian's settings change; revision: after a save)
                readonly property list<string> adopted: Workspace.config && Workspace.revision >= 0 && Workspace.isOpen
                                                        ? root.adoptedSettings() : []
                visible: obsidianRow.adopted.length > 0
                title: qsTr("Settings from Obsidian")
                description: qsTr("Taken from the Obsidian vault's settings (.obsidian): %1. They are saved to .brulion/config.json when you change a setting here.")
                             .arg(root.obsidianLabels(obsidianRow.adopted))
                BButton {
                    objectName: "saveObsidianSettings"
                    text: qsTr("Save to the notebook")
                    iconName: "check"
                    size: "small"
                    onClicked: Workspace.saveAdoptedConfig()
                }
            }
            ShellSettingRow {
                title: qsTr("Journal folder")
                description: qsTr("Where the daily pages are kept. Empty: the top of the notebook.")
                ConfigField { key: "journalsFolder"; leadingIcon: "folder" }
            }
            ShellSettingRow {
                title: qsTr("Journal file names")
                description: qsTr("Date format, e.g. yyyy-MM-dd or dd.MM.yyyy. Today: %1")
                             .arg(Workspace.journalPath(AppController.today()))
                ConfigField {
                    key: "journalFileFormat"
                    invalidText: qsTr("The format needs a day, a month and a year.")
                }
            }
            ShellSettingRow {
                title: qsTr("Journal template")
                description: qsTr("New daily pages start with this page.")
                ConfigField { key: "journalTemplate"; leadingIcon: "file-text" }
            }
            // Weekly (ISO week) and monthly notes (docs/SYNTAX.md §1 "Weekly and monthly notes").
            ShellSettingRow {
                title: qsTr("Weekly notes folder")
                description: qsTr("Empty: the top of the notebook. Open this week's note with Ctrl+Alt+W or a week number in the calendar.")
                ConfigField { objectName: "weeklyFolderField"; key: "weeklyFolder"; leadingIcon: "folder"; placeholderText: qsTr("(top level)") }
            }
            ShellSettingRow {
                title: qsTr("Weekly note file names")
                // (revision: the example follows a format just saved)
                description: qsTr("yyyy is the week's year, ww its number (w without a leading zero), text in 'quotes'. This week: %1")
                             .arg(Workspace.revision >= 0 ? root.periodicPath("week") : "")
                ConfigField {
                    objectName: "weeklyFileFormatField"
                    key: "weeklyFileFormat"
                    invalidText: qsTr("The format needs a year (yyyy) and a week (ww), other letters in 'quotes'.")
                }
            }
            ShellSettingRow {
                title: qsTr("Weekly note template")
                description: qsTr("New weekly notes start with this page: {{date}} is the Monday, {{end}} the Sunday, {{week}} the week's number.")
                ConfigField { key: "weeklyTemplate"; leadingIcon: "file-text" }
            }
            ShellSettingRow {
                title: qsTr("Monthly notes folder")
                description: qsTr("Empty: the top of the notebook. Open this month's note with Ctrl+Alt+M or the month's title in the calendar.")
                ConfigField { objectName: "monthlyFolderField"; key: "monthlyFolder"; leadingIcon: "folder"; placeholderText: qsTr("(top level)") }
            }
            ShellSettingRow {
                title: qsTr("Monthly note file names")
                description: qsTr("Date format of the month, e.g. yyyy-MM or MMMM yyyy. This month: %1")
                             .arg(Workspace.revision >= 0 ? root.periodicPath("month") : "")
                ConfigField {
                    objectName: "monthlyFileFormatField"
                    key: "monthlyFileFormat"
                    invalidText: qsTr("The format needs a month and a year, and no day.")
                }
            }
            ShellSettingRow {
                title: qsTr("Monthly note template")
                description: qsTr("New monthly notes start with this page: {{date}} is the 1st, {{end}} the last day, {{month}} the month's name.")
                ConfigField { key: "monthlyTemplate"; leadingIcon: "file-text" }
            }
            ShellSettingRow {
                title: qsTr("Templates folder")
                ConfigField { key: "templatesFolder"; leadingIcon: "folder" }
            }
            ShellSettingRow {
                title: qsTr("Attachments folder")
                description: qsTr("Pasted images and dropped files go here.")
                ConfigField { key: "attachmentsFolder"; leadingIcon: "folder" }
            }
            ShellSettingRow {
                title: qsTr("Folder for new pages")
                description: qsTr("Empty: the top of the notebook.")
                ConfigField { key: "newPagesFolder"; leadingIcon: "folder"; placeholderText: qsTr("(top level)") }
            }
            ShellSettingRow {
                title: qsTr("Default reminder time")
                description: qsTr("For reminders written without a time (⏰ 2026-10-15).")
                ConfigField {
                    id: defaultReminderTimeField
                    objectName: "defaultReminderTimeField" // (the shell's self-test)
                    key: "defaultReminderTime"
                    leadingIcon: "clock"
                    invalidText: qsTr("Use HH:mm, e.g. 09:00.")
                    Layout.preferredWidth: 112
                    inputMethodHints: Qt.ImhPreferNumbers
                }
                BIconButton {
                    focusPolicy: Qt.StrongFocus // (The focus taken: the time typed is saved first.)
                    objectName: "defaultReminderTimeClock"
                    iconName: "clock"
                    label: qsTr("Pick a time on a clock")
                    variant: "secondary"
                    onClicked: defaultReminderTimeDialog.openFor(defaultReminderTimeField.configText !== ""
                                                                ? defaultReminderTimeField.configText : "09:00")

                    BTimePickerDialog {
                        id: defaultReminderTimeDialog
                        objectName: "defaultReminderTimeDialog" // (the shell's self-test)
                        onPicked: (value) => defaultReminderTimeField.applyValue(value)
                    }
                }
            }
            ShellSettingRow {
                title: qsTr("First day of the week")
                BSegmented {
                    accessibleName: qsTr("First day of the week")
                    model: [
                        { value: 1, text: qsTr("Monday") },
                        { value: 7, text: qsTr("Sunday") },
                        { value: 6, text: qsTr("Saturday") }
                    ]
                    currentValue: Workspace.config.weekStartsOn
                    onActivated: (value) => Workspace.setConfig({ weekStartsOn: value })
                }
            }
            BCard {
                Layout.fillWidth: true
                visible: warnings.text !== ""
                tone: "warning"
                padding: Theme.space3
                BText {
                    id: warnings
                    width: parent.width
                    // (config: also Obsidian's settings, which no file revision follows)
                    text: Workspace.config && Workspace.revision >= 0 ? root.configWarnings().join("\n") : ""
                    wrapMode: Text.Wrap
                }
            }
        }
    }

    // Drawn by Atrament (settingsAtrament): the Notebook group's rows from vaultRows(), its warnings
    // (QML) under its card, the reminder time's clock dialog its own.
    Component {
        id: vaultAtramentSection
        ColumnLayout {
            spacing: Theme.space4
            SettingsAtramentSlot {
                Layout.fillWidth: true
                settingsView: root
                heading: qsTr("Notebook")
                note: qsTr("These settings travel with the notebook to all your devices.")
                rows: root.vaultRows()
                // (Its self-test: ctest tst_views_qml_atrament_notebook_settings.)
                selfTestScript: "notebook-settings-atrament-selftest"
                selfTestUrl: Qt.resolvedUrl("../dev/SettingsNotebookAtramentSelfTest.qml")
            }
            BCard {
                Layout.fillWidth: true
                visible: vaultWarnings.text !== ""
                tone: "warning"
                padding: Theme.space3
                BText {
                    id: vaultWarnings
                    width: parent.width
                    text: Workspace.config && Workspace.revision >= 0 ? root.configWarnings().join("\n") : ""
                    wrapMode: Text.Wrap
                }
            }
            BTimePickerDialog {
                id: atramentReminderTimeDialog
                onPicked: (value) => root.saveConfig("defaultReminderTime", value)
            }
            Connections {
                target: root
                function onReminderTimeRequested(): void {
                    const now = "" + AppController.routeText(Workspace.config, "defaultReminderTime")
                    atramentReminderTimeDialog.openFor(now !== "" ? now : "09:00")
                }
            }
        }
    }

    Component {
        id: extensionsSection
        ColumnLayout {
            spacing: Theme.space8

            // Drawn by Atrament (settingsAtrament): the Extensions group's rows from extensionsRows().
            SettingsAtramentSlot {
                visible: root.settingsAtrament
                active: root.settingsAtrament
                Layout.fillWidth: true
                settingsView: root
                heading: qsTr("Extensions")
                note: qsTr("Extensions add views, commands and reactions to Brulion. They read and write only the open notebook, in plain Markdown that other apps read too.")
                rows: root.extensionsRows()
                // (Its self-test: ctest tst_views_qml_atrament_extension_settings.)
                selfTestScript: "extension-settings-atrament-selftest"
                selfTestUrl: Qt.resolvedUrl("../dev/SettingsExtensionsAtramentSelfTest.qml")
            }
            SettingsGroup {
                visible: !root.settingsAtrament
                heading: qsTr("Extensions")
                note: qsTr("Extensions add views, commands and reactions to Brulion. They read and write only the open notebook, in plain Markdown that other apps read too.")

                // Extensions' own notifications (brulion.notify → NotificationCenter::post; docs/EXTENSIONS.md).
                SettingSwitch {
                    objectName: "extensionsNotifySetting"
                    text: qsTr("Let extensions send notifications")
                    description: qsTr("An extension tells you something with its name in the title: at most 10 an hour from one extension. Each is kept under Notifications.")
                    iconName: "bell"
                    checked: AppSettings.extensionsNotify
                    onToggled: AppSettings.extensionsNotify = checked
                }
                SettingSwitch {
                    objectName: "habitsSetting"
                    text: qsTr("Habits")
                    description: qsTr("Daily points ticked in the journal, with streaks and a month grid.")
                    iconName: "flame"
                    checked: AppSettings.habitsEnabled
                    onToggled: AppSettings.habitsEnabled = checked
                }
                BuiltinSourceRow {
                    objectName: "habitsSourceSetting"
                    visible: AppSettings.habitsEnabled
                    builtin: "nawyki"
                    title: qsTr("The habits' code")
                    pageText: qsTr("Habits run from their page in this notebook (%1): change the code there. Restore puts the page in the trash, and the built-in code runs again.")
                    restoredText: qsTr("The built-in habits run again; their page is in the trash.")
                }
                // Its own settings and buttons (brulion.settings), under its code's row.
                Repeater {
                    model: root.extensionSettingRows("nawyki", AppSettings.habitsEnabled)
                    delegate: ShellExtensionSettingRow { extension: "nawyki" }
                }
                SettingSwitch {
                    objectName: "gymSetting"
                    text: qsTr("Gym")
                    description: qsTr("Workouts in the journal, plans that add weight, a rest timer and your progress.")
                    iconName: "dumbbell"
                    checked: AppSettings.gymEnabled
                    onToggled: AppSettings.gymEnabled = checked
                }
                BuiltinSourceRow {
                    objectName: "gymSourceSetting"
                    visible: AppSettings.gymEnabled
                    builtin: "silownia"
                    title: qsTr("The gym's code")
                    pageText: qsTr("The gym runs from its page in this notebook (%1): change the code there. Restore puts the page in the trash, and the built-in code runs again.")
                    restoredText: qsTr("The built-in gym runs again; its page is in the trash.")
                }
                // Its own settings and buttons (brulion.settings), under its code's row.
                Repeater {
                    model: root.extensionSettingRows("silownia", AppSettings.gymEnabled)
                    delegate: ShellExtensionSettingRow { extension: "silownia" }
                }
                SettingSwitch {
                    objectName: "flashcardsSetting"
                    text: qsTr("Flashcards")
                    description: qsTr("Cards written in your notes (“Question::Answer”, clozes, #card), shown again just before you would forget them.")
                    iconName: "layers"
                    checked: AppSettings.flashcardsEnabled
                    onToggled: AppSettings.flashcardsEnabled = checked
                }
                ShellSettingRow {
                    visible: AppSettings.flashcardsEnabled
                    title: qsTr("New cards a day")
                    description: qsTr("How many cards never studied a session brings each day (at the end of a session you can learn more).")
                    BSegmented {
                        objectName: "flashcardsNewSetting"
                        accessibleName: qsTr("New cards a day")
                        model: [{ value: 5, text: "5" }, { value: 10, text: "10" }, { value: 20, text: "20" },
                                { value: 30, text: "30" }, { value: 50, text: "50" }]
                        currentValue: AppSettings.flashcardsNewPerDay
                        onActivated: (value) => AppSettings.flashcardsNewPerDay = value
                    }
                }
                SettingSwitch {
                    objectName: "flashcardsTypeAnswerSetting"
                    visible: AppSettings.flashcardsEnabled
                    text: qsTr("Type the answer")
                    description: qsTr("A field for your answer before a card's answer is shown; the review then says whether it was right. On this device.")
                    checked: AppSettings.flashcardsTypeAnswer
                    onToggled: AppSettings.flashcardsTypeAnswer = checked
                }
                ShellSettingRow {
                    visible: AppSettings.flashcardsEnabled
                    title: qsTr("Desired retention")
                    description: qsTr("The chance of remembering a card when it comes back: higher means more reviews.")
                    BSegmented {
                        objectName: "flashcardsRetentionSetting"
                        accessibleName: qsTr("Desired retention")
                        model: [{ value: 80, text: "80 %" }, { value: 85, text: "85 %" }, { value: 90, text: "90 %" },
                                { value: 95, text: "95 %" }]
                        currentValue: AppSettings.flashcardsRetention
                        onActivated: (value) => AppSettings.flashcardsRetention = value
                    }
                }
                ShellSettingRow {
                    visible: AppSettings.flashcardsEnabled
                    title: qsTr("Tags of decks")
                    description: qsTr("A note with one of these tags (or a tag under one, #flashcards/spanish) is a deck. Kept in this notebook; one without tags uses this device's.")
                    BTextField {
                        id: flashcardsTagsField
                        objectName: "flashcardsTagsSetting"
                        readonly property string notebookTags: AppController.routeText(Workspace.config.flashcards, "tags")
                        Layout.preferredWidth: Theme.compact ? -1 : 260
                        Layout.fillWidth: Theme.compact
                        Binding on text { value: flashcardsTagsField.notebookTags !== "" ? flashcardsTagsField.notebookTags : AppSettings.flashcardsTags }
                        placeholderText: "flashcards, fiszki"
                        accessibleName: qsTr("Tags of decks")
                        inputMethodHints: Qt.ImhNoAutoUppercase | Qt.ImhNoPredictiveText
                        onEditingFinished: {
                            if (Workspace.isOpen)
                                errorText = Workspace.setConfig({ flashcards: { tags: text } }) ? "" : qsTr("This value cannot be used.")
                            else
                                AppSettings.flashcardsTags = text
                        }
                    }
                }
                ShellSettingRow {
                    visible: AppSettings.flashcardsEnabled
                    title: qsTr("Card separators")
                    description: qsTr("Single-line cards: the question, the separator, the answer; the longer one asks both ways. Kept in this notebook. Empty switches one off.")
                    ColumnLayout {
                        spacing: Theme.space2
                        FlashcardsField {
                            objectName: "flashcardsSingleSetting"
                            key: "singleLineSeparator"
                            placeholderText: "::"
                            accessibleName: qsTr("Single-line separator")
                        }
                        FlashcardsField {
                            objectName: "flashcardsSingleReversedSetting"
                            key: "singleLineReversedSeparator"
                            placeholderText: ":::"
                            accessibleName: qsTr("Single-line separator, both ways")
                        }
                    }
                }
                ShellSettingRow {
                    visible: AppSettings.flashcardsEnabled
                    title: qsTr("Multi-line separators")
                    description: qsTr("A line that is only this text splits a multi-line card into the question above and the answer below; the second one asks both ways. Empty switches one off.")
                    ColumnLayout {
                        spacing: Theme.space2
                        FlashcardsField {
                            objectName: "flashcardsMultiSetting"
                            key: "multilineSeparator"
                            placeholderText: "?"
                            accessibleName: qsTr("Multi-line separator")
                        }
                        FlashcardsField {
                            objectName: "flashcardsMultiReversedSetting"
                            key: "multilineReversedSeparator"
                            placeholderText: "??"
                            accessibleName: qsTr("Multi-line separator, both ways")
                        }
                    }
                }
                ShellSettingRow {
                    visible: AppSettings.flashcardsEnabled
                    title: qsTr("End of a multi-line card")
                    description: qsTr("A line that is only this text ends a multi-line card or a cloze card, so that it can hold blank lines (for example ---). Empty: a blank line ends it.")
                    FlashcardsField {
                        objectName: "flashcardsEndMarkerSetting"
                        key: "multilineEndMarker"
                        accessibleName: qsTr("End of a multi-line card")
                    }
                }
                SettingSwitch {
                    objectName: "flashcardsHighlightsSetting"
                    visible: AppSettings.flashcardsEnabled
                    text: qsTr("Clozes from ==highlights==")
                    description: qsTr("A line with ==an answer== (or ==1;;an answer;;a hint==) is a cloze card. Kept in this notebook.")
                    checked: AppController.routeFlag(Workspace.config.flashcards, "clozeHighlights")
                    enabled: Workspace.isOpen
                    onToggled: Workspace.setConfig({ flashcards: { clozeHighlights: checked } })
                }
                SettingSwitch {
                    objectName: "flashcardsBoldSetting"
                    visible: AppSettings.flashcardsEnabled
                    text: qsTr("Clozes from **bold text**")
                    description: qsTr("A line with **an answer** (or **1;;an answer;;a hint**) is a cloze card. Kept in this notebook.")
                    checked: AppController.routeFlag(Workspace.config.flashcards, "clozeBold")
                    enabled: Workspace.isOpen
                    onToggled: Workspace.setConfig({ flashcards: { clozeBold: checked } })
                }
                SettingSwitch {
                    objectName: "flashcardsCurlySetting"
                    visible: AppSettings.flashcardsEnabled
                    text: qsTr("Clozes from {{curly brackets}}")
                    description: qsTr("A line with {{an answer}} (or {{1;;an answer;;a hint}}) is a cloze card. Anki's {{c1::answer::hint}} always is. Kept in this notebook.")
                    checked: AppController.routeFlag(Workspace.config.flashcards, "clozeCurly")
                    enabled: Workspace.isOpen
                    onToggled: Workspace.setConfig({ flashcards: { clozeCurly: checked } })
                }
                SettingSwitch {
                    objectName: "flashcardsClozesAsInputsSetting"
                    visible: AppSettings.flashcardsEnabled
                    text: qsTr("Type the words of clozes")
                    description: qsTr("A cloze card asks for its hidden words in a field, checked when you show the answer, as the plugin's “convert cloze patterns to inputs”. Kept in this notebook.")
                    checked: AppController.routeFlag(Workspace.config.flashcards, "clozesAsInputs")
                    enabled: Workspace.isOpen
                    onToggled: Workspace.setConfig({ flashcards: { clozesAsInputs: checked } })
                }
                SettingSwitch {
                    objectName: "flashcardsFoldersSetting"
                    visible: AppSettings.flashcardsEnabled
                    text: qsTr("Folders as decks")
                    description: qsTr("Every note in a folder is read for cards, tagged or not, and its cards are in the deck of its folder (sub-folders are sub-decks), whatever their tags say. Notes outside any folder keep their tags. Kept in this notebook.")
                    checked: AppController.routeFlag(Workspace.config.flashcards, "foldersAsDecks")
                    enabled: Workspace.isOpen
                    onToggled: Workspace.setConfig({ flashcards: { foldersAsDecks: checked } })
                }
                ShellSettingRow {
                    visible: AppSettings.flashcardsEnabled
                    title: qsTr("Tags of notes to review")
                    description: qsTr("A note with one of these tags (or a tag under one) is reviewed as a whole: its state goes into its header (sr-due, sr-interval, sr-ease), as in the Spaced Repetition plugin. Kept in this notebook; empty: #review.")
                    FlashcardsField {
                        objectName: "flashcardsReviewTagsSetting"
                        key: "reviewTags"
                        placeholderText: "review"
                        accessibleName: qsTr("Tags of notes to review")
                    }
                }
                // The plugin's cloze patterns of one's own, one a line (they hold ";;": no other separator).
                ShellSettingRow {
                    id: clozePatternsRow
                    visible: AppSettings.flashcardsEnabled
                    title: qsTr("Cloze patterns")
                    description: qsTr("One a line, as in the Spaced Repetition plugin: the text before, [123;;]answer[;;hint], the text after — for example <<[123;;]answer[;;hint]>>. Kept in this notebook.")
                    readonly property string configText: AppController.routeText(Workspace.config.flashcards, "clozePatterns")
                    BTextArea {
                        id: clozePatternsField
                        objectName: "flashcardsClozePatternsSetting"
                        Layout.fillWidth: true
                        Layout.preferredHeight: Math.max(implicitHeight, 64)
                        monospace: true
                        enabled: Workspace.isOpen
                        accessibleName: qsTr("Cloze patterns")
                        Binding on text { value: clozePatternsRow.configText; when: !clozePatternsField.activeFocus }
                        onActiveFocusChanged: {
                            if (!activeFocus && text !== clozePatternsRow.configText)
                                Workspace.setConfig({ flashcards: { clozePatterns: text } })
                        }
                    }
                }
                // The plugin's tags and folders to ignore (docs/SYNTAX.md §15 "Settings of the cards").
                ShellSettingRow {
                    visible: AppSettings.flashcardsEnabled
                    title: qsTr("Tags to ignore")
                    description: qsTr("A note with one of these tags (or a tag under one) gives no flashcards. Kept in this notebook.")
                    FlashcardsField {
                        objectName: "flashcardsTagsToIgnoreSetting"
                        key: "tagsToIgnore"
                        placeholderText: qsTr("none")
                        accessibleName: qsTr("Tags to ignore")
                    }
                }
                ShellSettingRow {
                    visible: AppSettings.flashcardsEnabled
                    title: qsTr("Tags of notes not to review")
                    description: qsTr("A note to review with one of these tags is left out of the notes' reviews. Kept in this notebook.")
                    FlashcardsField {
                        objectName: "flashcardsNoteTagsToIgnoreSetting"
                        key: "noteTagsToIgnore"
                        placeholderText: qsTr("none")
                        accessibleName: qsTr("Tags of notes not to review")
                    }
                }
                ShellSettingRow {
                    visible: AppSettings.flashcardsEnabled
                    title: qsTr("Folders to ignore")
                    description: qsTr("Notes in these folders (paths or patterns like Archive/** separated by commas) give no flashcards and are not reviewed. Kept in this notebook.")
                    FlashcardsField {
                        objectName: "flashcardsFoldersToIgnoreSetting"
                        key: "foldersToIgnore"
                        placeholderText: qsTr("none")
                        accessibleName: qsTr("Folders to ignore")
                    }
                }
                // The plugin's note-review algorithm (docs/SYNTAX.md §15 "Notes to review").
                ShellSettingRow {
                    visible: AppSettings.flashcardsEnabled
                    title: qsTr("Base ease of notes")
                    description: qsTr("A new note's ease, as in the Spaced Repetition plugin (130–1000; 250). Kept in this notebook.")
                    FlashcardsField {
                        objectName: "flashcardsBaseEaseSetting"
                        key: "baseEase"
                        placeholderText: "250"
                        accessibleName: qsTr("Base ease of notes")
                    }
                }
                ShellSettingRow {
                    visible: AppSettings.flashcardsEnabled
                    title: qsTr("Easy bonus")
                    description: qsTr("How much longer a note waits after Easy than after Good (1–5; 1.3). Kept in this notebook.")
                    FlashcardsField {
                        objectName: "flashcardsEasyBonusSetting"
                        key: "easyBonus"
                        placeholderText: "1.3"
                        accessibleName: qsTr("Easy bonus")
                    }
                }
                ShellSettingRow {
                    visible: AppSettings.flashcardsEnabled
                    title: qsTr("Interval after Hard")
                    description: qsTr("A note's interval is multiplied by this after Hard (0.1–1; 0.5). Kept in this notebook.")
                    FlashcardsField {
                        objectName: "flashcardsHardFactorSetting"
                        key: "lapsesIntervalChange"
                        placeholderText: "0.5"
                        accessibleName: qsTr("Interval after Hard")
                    }
                }
                ShellSettingRow {
                    visible: AppSettings.flashcardsEnabled
                    title: qsTr("Longest interval of notes")
                    description: qsTr("In days (1–36525; a hundred years). Kept in this notebook.")
                    FlashcardsField {
                        objectName: "flashcardsMaxIntervalSetting"
                        key: "maxNoteInterval"
                        placeholderText: "36525"
                        accessibleName: qsTr("Longest interval of notes")
                    }
                }
                SettingSwitch {
                    objectName: "flashcardsRandomNoteSetting"
                    visible: AppSettings.flashcardsEnabled
                    text: qsTr("Review notes in random order")
                    description: qsTr("The next note to review is drawn from the due ones (then the new ones) instead of the earliest first, as the plugin's “open a random note”. Kept in this notebook.")
                    checked: AppController.routeFlag(Workspace.config.flashcards, "openRandomNote")
                    enabled: Workspace.isOpen
                    onToggled: Workspace.setConfig({ flashcards: { openRandomNote: checked } })
                }
                SettingSwitch {
                    objectName: "flashcardsLoadBalanceSetting"
                    visible: AppSettings.flashcardsEnabled
                    text: qsTr("Balance the notes' review days")
                    description: qsTr("A note's next review moves to the quietest day near it, as the plugin's load balancing does. Kept in this notebook.")
                    checked: AppController.routeFlag(Workspace.config.flashcards, "loadBalance")
                    enabled: Workspace.isOpen
                    onToggled: Workspace.setConfig({ flashcards: { loadBalance: checked } })
                }
                // FSRS fitted to this notebook's own reviews (Workspace.fitFlashcards; docs/SYNTAX.md
                // §15 "Fitting the parameters"): what came of the last fit, or which parameters are used.
                ShellSettingRow {
                    id: fsrsRow
                    objectName: "flashcardsFitSetting"
                    visible: AppSettings.flashcardsEnabled
                    property bool fitting: false
                    property string outcome: ""
                    readonly property bool own: AppController.routeText(Workspace.config.flashcards, "fsrsWeights") !== ""
                    title: qsTr("Fit to my reviews")
                    description: fsrsRow.fitting ? qsTr("Fitting FSRS to the review log…")
                                 : fsrsRow.outcome !== "" ? fsrsRow.outcome
                                 : fsrsRow.own ? qsTr("Cards are scheduled with parameters fitted to this notebook's reviews.")
                                 : qsTr("Cards are scheduled with FSRS's default parameters. Fitting them to your review log predicts when you forget better (kept in this notebook).")
                    Connections {
                        target: Workspace
                        function onFlashcardsFitted(result: var, text: string): void {
                            fsrsRow.outcome = text
                            fsrsRow.fitting = false
                        }
                    }
                    BButton {
                        objectName: "flashcardsFitButton"
                        Layout.alignment: Qt.AlignVCenter
                        size: "small"
                        text: qsTr("Fit")
                        enabled: Workspace.isOpen && !fsrsRow.fitting
                        onClicked: {
                            fsrsRow.fitting = true
                            fsrsRow.outcome = ""
                            Workspace.fitFlashcards(false)
                        }
                    }
                    BButton {
                        objectName: "flashcardsDefaultWeightsButton"
                        Layout.alignment: Qt.AlignVCenter
                        size: "small"
                        variant: "ghost"
                        visible: fsrsRow.own
                        text: qsTr("Use the defaults")
                        enabled: Workspace.isOpen && !fsrsRow.fitting
                        onClicked: {
                            fsrsRow.outcome = ""
                            Workspace.setConfig({ flashcards: { fsrsWeights: "" } })
                        }
                    }
                }
                BuiltinSourceRow {
                    objectName: "flashcardsSourceSetting"
                    visible: AppSettings.flashcardsEnabled
                    builtin: "fiszki"
                    title: qsTr("The flashcards' code")
                    pageText: qsTr("Flashcards run from their page in this notebook (%1): change the code there. Restore puts the page in the trash, and the built-in code runs again.")
                    restoredText: qsTr("The built-in flashcards run again; their page is in the trash.")
                }
                // Its own settings and buttons (brulion.settings), under its code's row.
                Repeater {
                    model: root.extensionSettingRows("fiszki", AppSettings.flashcardsEnabled)
                    delegate: ShellExtensionSettingRow { extension: "fiszki" }
                }
            }

            SettingsGroup {
                heading: qsTr("In this notebook")
                note: qsTr("Your extensions are pages tagged #rozszerzenie (or #extension). Code from another device, a sync or an import runs only after you approve it.")

                ShellSettingRow {
                    objectName: "extensionsTools"
                    title: qsTr("Write an extension")
                    description: qsTr("A new page with an example: a command, a view and a reaction. The Luau console evaluates code and shows what extensions print.")
                    BButton {
                        objectName: "newExtension"
                        size: "small"
                        iconName: "plus"
                        text: qsTr("New extension")
                        onClicked: {
                            const path = Workspace.extensions.createExtension()
                            if (path !== "")
                                AppController.openPage(path)
                        }
                    }
                    BButton {
                        size: "small"
                        variant: "ghost"
                        iconName: "terminal"
                        text: qsTr("Console")
                        onClicked: AppController.navigate({ view: "console" })
                    }
                }

                Repeater {
                    model: Workspace.extensions.list
                    // The extension's row, and its own settings and buttons (brulion.settings) under it.
                    delegate: ColumnLayout {
                        id: extRow
                        required property string extId
                        required property string extTitle
                        required property string extKind
                        required property string extState
                        required property string extMessage
                        required property string extPath
                        required property string extPermissions
                        required property string extDescription
                        required property int extCommands
                        required property int extViews
                        required property int extHooks
                        required property int extErrorLine
                        required property int extSettings
                        required property string extModules
                        required property int extTypes
                        required property string extTypeMessage
                        /// Live code an AI agent (a live client) loaded for this run of the app
                        /// (docs/EXTENSIONS.md "Live code"): its description is who sent it.
                        readonly property bool live: extRow.extKind === "live"
                        /// Its settings and buttons (none while it does not run).
                        readonly property list<var> settingRows: root.extensionSettingRows(extRow.extId, extRow.extState === "running")
                        visible: extRow.extKind === "page" || extRow.live
                        Layout.fillWidth: true
                        spacing: Theme.compact ? Theme.space6 : Theme.space8

                        ShellSettingRow {
                            objectName: extRow.live ? "extensionLiveRow" : "extensionRow"
                            title: extRow.extTitle
                            description: root.extensionStateText(extRow.extState, extRow.extMessage, extRow.extErrorLine,
                                                                 extRow.extCommands, extRow.extViews, extRow.extHooks)
                                         + (extRow.extPermissions !== "" ? "\n" + qsTr("May: %1").arg(extRow.extPermissions) : "")
                                         + (extRow.extModules !== "" ? "\n" + qsTr("Uses the code of: %1").arg(extRow.extModules) : "")
                                         + (extRow.extTypes > 0 ? "\n" + qsTr("Type check: %n warning(s), %1", "", extRow.extTypes).arg(extRow.extTypeMessage) : "")
                                         + (extRow.extDescription === "" ? ""
                                            : extRow.live ? "\n" + qsTr("From %1 — for this run of the app only").arg(extRow.extDescription)
                                            : "\n" + extRow.extDescription)
                            BBadge {
                                objectName: "extensionLiveBadge"
                                visible: extRow.live
                                text: qsTr("Live")
                                variant: "accent"
                            }
                            BButton {
                                objectName: "extensionLiveRemove"
                                visible: extRow.live
                                size: "small"
                                iconName: "x"
                                text: qsTr("Remove")
                                onClicked: Workspace.extensions.unloadLive(extRow.extId)
                            }
                            BButton {
                                visible: !extRow.live
                                size: "small"
                                variant: "ghost"
                                iconName: "code"
                                text: extRow.extState === "error" && extRow.extErrorLine >= 0 ? qsTr("Line %1").arg(extRow.extErrorLine + 1)
                                                                                             : qsTr("Code")
                                onClicked: AppController.openPage(extRow.extPath, extRow.extState === "error" ? extRow.extErrorLine : -1)
                            }
                            BButton {
                                objectName: "approveExtension"
                                visible: extRow.extState === "approval"
                                size: "small"
                                variant: "primary"
                                iconName: "shield-check"
                                text: qsTr("Read and run")
                                onClicked: AppController.requestUiAction("approveExtension:" + extRow.extPath)
                            }
                            BIconButton {
                                objectName: "extensionCopyButton"
                                visible: !extRow.live
                                size: "small"
                                iconName: "copy"
                                label: qsTr("Copy to another notebook")
                                onClicked: AppController.requestUiAction("copyExtension:" + extRow.extPath)
                            }
                            BButton {
                                visible: !extRow.live && (extRow.extState === "running" || extRow.extState === "error" || extRow.extState === "off")
                                size: "small"
                                text: extRow.extState === "off" ? qsTr("Switch on") : qsTr("Switch off")
                                onClicked: Workspace.extensions.setPageOn(extRow.extPath, extRow.extState === "off")
                            }
                        }
                        // Its settings and buttons, set in under its row.
                        ColumnLayout {
                            objectName: "extensionOwnSettings"
                            Layout.fillWidth: true
                            Layout.leftMargin: Theme.space5
                            visible: extRow.settingRows.length > 0
                            spacing: Theme.space4
                            Repeater {
                                model: extRow.settingRows
                                delegate: ShellExtensionSettingRow { extension: extRow.extId }
                            }
                        }
                    }
                }
            }
        }
    }

    // AI: the AI for extensions on this device (the provider, the key, the model, the assistant),
    // AI agents, the devices that steer them, Code mode, scheduled conversations, the remote MCP
    // server and speech recognition — a section of their own (Settings → AI).
    Component {
        id: aiSection
        ColumnLayout {
            spacing: Theme.space8

            // AI for extensions (brulion.ai) on this device: the provider, the key, the model — or a
            // model that runs on the device itself (AppController.localAi), in builds that have one.
            // Drawn by Atrament (settingsAtrament): the AI group's rows from aiRows().
            SettingsAtramentSlot {
                visible: root.settingsAtrament
                active: root.settingsAtrament
                Layout.fillWidth: true
                settingsView: root
                heading: qsTr("Assistant and model")
                note: aiGroup.note
                rows: root.aiRows()
                // (Its self-test: ctest tst_views_qml_atrament_ai_settings.)
                selfTestScript: "ai-settings-atrament-selftest"
                selfTestUrl: Qt.resolvedUrl("../dev/SettingsAiAtramentSelfTest.qml")
            }
            SettingsGroup {
                id: aiGroup
                objectName: "aiSettings"
                visible: !root.settingsAtrament
                heading: qsTr("Assistant and model")
                note: qsTr("Extensions with the “ai” permission can ask a model about your notes. An API key is billed by use; your own server or the model on this device needs none. The key stays on this device.") + (AppSettings.acpProgramsAvailable ? " " + qsTr("A subscription works with an AI agent on this computer: see “AI agents” below.") : AppSettings.acpAvailable ? " " + qsTr("A subscription works with an AI agent on a computer of yours: see “AI agents” below.") : "")

                SettingSwitch {
                    objectName: "assistantSetting"
                    text: qsTr("AI assistant")
                    description: qsTr("The ✨ button: ask about your notes or ask for changes, each with your yes. Answers go into today's note.")
                    iconName: "sparkles"
                    checked: AppSettings.assistantEnabled
                    onToggled: AppSettings.assistantEnabled = checked
                }
                BuiltinSourceRow {
                    objectName: "assistantSourceSetting"
                    visible: AppSettings.assistantEnabled
                    builtin: "asystent"
                    title: qsTr("The assistant's code")
                    pageText: qsTr("The AI assistant runs from its page in this notebook (%1): change its tools and instructions there. Restore puts the page in the trash, and the built-in code runs again.")
                    restoredText: qsTr("The built-in AI assistant runs again; its page is in the trash.")
                }
                // Its own settings and buttons (brulion.settings), under its code's row.
                Repeater {
                    model: root.extensionSettingRows("asystent", AppSettings.assistantEnabled)
                    delegate: ShellExtensionSettingRow { extension: "asystent" }
                }
                ShellSettingRow {
                    title: qsTr("Provider")
                    description: root.aiLocal
                                 ? qsTr("A small model that runs on this device: no key, no account, and nothing you ask leaves the device. Slower and less able than Claude.")
                                 : AppSettings.aiProvider === "openai"
                                   ? qsTr("Any API that speaks OpenAI's chat format: OpenAI, OpenRouter, or Ollama and LM Studio on your own computer.")
                                   : qsTr("Claude by Anthropic: a key from platform.claude.com (Settings → API keys).")
                    BSegmented {
                        objectName: "aiProviderSetting"
                        accessibleName: qsTr("Provider")
                        model: AppController.localAi.available ? root.aiProvidersWithLocal : root.aiProviders
                        currentValue: AppSettings.aiProvider
                        onActivated: (value) => AppSettings.aiProvider = "" + value
                    }
                }
                // The model on the device: which one, its files (downloaded here), its license.
                ShellSettingRow {
                    objectName: "aiLocalModelRow"
                    visible: root.aiLocal
                    title: qsTr("Model")
                    // (An adapted model: the model under it and its maker, who trained it further.
                    // A model that reads text only: which one looks at pictures in its place. A file
                    // of the user's own: what it is.)
                    description: root.aiLocalAbout()
                    BSegmented {
                        objectName: "aiLocalModelSetting"
                        accessibleName: qsTr("Model")
                        model: AppController.localAi.choices
                        currentValue: AppController.localAi.model
                        onActivated: (value) => AppSettings.aiLocalModel = "" + value
                    }
                }
                ColumnLayout {
                    objectName: "aiLocalFiles"
                    visible: root.aiLocal
                    Layout.fillWidth: true
                    spacing: Theme.space3
                    ShellSettingRow {
                        Layout.fillWidth: true
                        title: qsTr("The model's files")
                        // (What is left to download when part of it is here — a file another model
                        // shares, a download that stopped —, and with which models it shares one;
                        // of a file of the user's own, where it is and whether it sees.)
                        description: root.aiFilesAbout()
                        BButton {
                            objectName: "aiLocalDownload"
                            visible: !AppController.localAi.modelHere && !AppController.localAi.downloading && !AppController.localAi.modelOwn
                            enabled: !AppController.localAi.downloadingOther
                            size: "small"
                            variant: "primary"
                            iconName: "download"
                            text: qsTr("Download")
                            onClicked: AppController.localAi.download()
                        }
                        BButton {
                            objectName: "aiLocalCancel"
                            visible: AppController.localAi.downloading
                            size: "small"
                            text: qsTr("Stop")
                            onClicked: AppController.localAi.cancelDownload()
                        }
                        BButton {
                            objectName: "aiLocalPictures"
                            visible: AppController.localAi.modelOwn && AppController.localAi.modelProjector === ""
                            enabled: !AppController.localAi.adding
                            size: "small"
                            variant: "ghost"
                            text: qsTr("Pictures…")
                            onClicked: projectorPicker.open()
                        }
                        BButton {
                            objectName: "aiLocalNoPictures"
                            visible: AppController.localAi.modelOwn && AppController.localAi.modelProjector !== ""
                            size: "small"
                            variant: "ghost"
                            text: qsTr("No pictures")
                            onClicked: AppController.localAi.removeProjector()
                        }
                        BButton {
                            objectName: "aiLocalRemove"
                            visible: AppController.localAi.modelHere || AppController.localAi.modelOwn
                            size: "small"
                            variant: "ghost"
                            text: qsTr("Remove")
                            onClicked: AppController.localAi.remove()
                        }
                    }
                    BProgressBar {
                        objectName: "aiLocalProgress"
                        Layout.fillWidth: true
                        visible: AppController.localAi.downloading
                        indeterminate: AppController.localAi.checking
                        value: AppController.localAi.progress
                    }
                }
                // A model of the user's own is called what they like ("": its file's name again).
                ShellSettingRow {
                    objectName: "aiOwnModelName"
                    visible: root.aiLocal && AppController.localAi.modelOwn
                    title: qsTr("Name")
                    description: qsTr("What the settings call this model. Empty: the name its file gives.")
                    BTextField {
                        objectName: "aiOwnModelNameField"
                        Layout.preferredWidth: Theme.compact ? -1 : 260
                        Layout.fillWidth: Theme.compact
                        text: AppController.localAi.modelName
                        accessibleName: qsTr("Name")
                        onEditingFinished: AppController.localAi.renameModel(text)
                    }
                }
                ShellSettingRow {
                    objectName: "aiLocalLicense"
                    visible: root.aiLocal && !AppController.localAi.modelOwn
                    title: qsTr("Whose model")
                    // (An adapted model is its maker's model still, under its licence — not made by them.)
                    description: AppController.localAi.modelAdapted
                                 ? qsTr("%1 made %2 (licence: %3) and does not endorse this version, which Brulion trained further for its assistant. Downloaded only when you ask.").arg(AppController.localAi.modelBaseMaker).arg(AppController.localAi.modelBase).arg(AppController.localAi.modelLicense)
                                 : qsTr("%1 made it (licence: %2). Downloaded only when you ask.").arg(AppController.localAi.modelMaker).arg(AppController.localAi.modelLicense)
                    BButton {
                        size: "small"
                        variant: "ghost"
                        text: qsTr("Licence")
                        onClicked: Workspace.openUrl(AppController.localAi.modelLicenseUrl)
                    }
                    BButton {
                        size: "small"
                        variant: "ghost"
                        text: qsTr("About the model")
                        onClicked: Workspace.openUrl(AppController.localAi.modelPageUrl)
                    }
                }
                // Models of the user's own: a GGUF file picked here — on Android copied into the
                // models folder — read and checked before it is offered (LocalAi.addModelFile).
                ShellSettingRow {
                    objectName: "aiOwnModels"
                    visible: root.aiLocal
                    title: qsTr("A model of your own")
                    description: root.aiOwnModelsAbout()
                    BButton {
                        objectName: "aiAddModelFile"
                        size: "small"
                        variant: "secondary"
                        iconName: "file"
                        text: qsTr("Add a model file…")
                        enabled: !AppController.localAi.adding
                        onClicked: ownModelPicker.open()
                    }
                }
                ColumnLayout {
                    objectName: "aiOwnAdding"
                    visible: root.aiLocal && (AppController.localAi.adding || AppController.localAi.addError !== "")
                    Layout.fillWidth: true
                    spacing: Theme.space2
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: Theme.space2
                        BText {
                            Layout.fillWidth: true
                            wrapMode: Text.Wrap
                            color: AppController.localAi.adding ? Theme.fgMuted : Theme.dangerText
                            text: AppController.localAi.adding ? AppController.localAi.addText : qsTr("Not added: %1").arg(AppController.localAi.addError)
                        }
                        BButton {
                            objectName: "aiOwnAddingStop"
                            visible: AppController.localAi.adding
                            size: "small"
                            text: qsTr("Stop")
                            onClicked: AppController.localAi.cancelAdding()
                        }
                    }
                    BProgressBar {
                        Layout.fillWidth: true
                        visible: AppController.localAi.adding
                        indeterminate: AppController.localAi.addProgress < 0
                        value: Math.max(0, AppController.localAi.addProgress)
                    }
                }
                Repeater {
                    model: AppController.localAi.ownModels
                    delegate: ShellSettingRow {
                        id: ownRow
                        required property var modelData
                        readonly property string ownId: AppController.routeText(ownRow.modelData, "id")
                        readonly property bool chosen: AppController.routeFlag(ownRow.modelData, "chosen")
                        objectName: "aiOwnModelRow"
                        visible: root.aiLocal
                        Layout.fillWidth: true
                        title: AppController.routeText(ownRow.modelData, "name")
                        description: AppController.routeFlag(ownRow.modelData, "here")
                                     ? AppController.routeText(ownRow.modelData, "details")
                                     : qsTr("%1 — its file is not there any more.").arg(AppController.routeText(ownRow.modelData, "details"))
                        BButton {
                            objectName: "aiOwnModelUse"
                            visible: !ownRow.chosen
                            size: "small"
                            variant: "ghost"
                            text: qsTr("Use")
                            onClicked: AppSettings.aiLocalModel = ownRow.ownId
                        }
                        BText {
                            visible: ownRow.chosen
                            color: Theme.fgMuted
                            text: qsTr("In use")
                        }
                    }
                }
                ShellSettingRow {
                    id: aiKeyRow
                    visible: !root.aiLocal
                    title: qsTr("API key")
                    description: AppSettings.hasAiKey ? qsTr("Saved on this device. Type a new one to replace it.")
                                                      : qsTr("Not set. It is kept only on this device, never in the notebook.")
                    BTextField {
                        id: aiKeyField
                        objectName: "aiKeySetting"
                        Layout.preferredWidth: Theme.compact ? -1 : 260
                        Layout.fillWidth: Theme.compact
                        echoMode: TextInput.Password
                        placeholderText: AppSettings.hasAiKey ? "••••••••" : (AppSettings.aiProvider === "openai" ? "sk-…" : "sk-ant-…")
                        accessibleName: qsTr("API key")
                        inputMethodHints: Qt.ImhNoAutoUppercase | Qt.ImhNoPredictiveText | Qt.ImhSensitiveData
                        onEditingFinished: {
                            if (aiKeyField.text !== "") {
                                if (AppSettings.setAiKey(aiKeyField.text))
                                    AppController.toast(qsTr("The key is saved on this device."), "success")
                                aiKeyField.text = ""
                            }
                        }
                    }
                    BButton {
                        visible: AppSettings.hasAiKey
                        size: "small"
                        variant: "ghost"
                        text: qsTr("Forget")
                        onClicked: AppSettings.setAiKey("")
                    }
                }
                ShellSettingRow {
                    visible: !root.aiLocal
                    title: qsTr("Model")
                    description: AppSettings.aiProvider === "openai" ? qsTr("Its name at the provider, e.g. the model you pulled into Ollama.")
                                                                     : qsTr("Empty: claude-opus-5-5. Cheaper and faster: claude-haiku-5-5.")
                    BTextField {
                        objectName: "aiModelSetting"
                        Layout.preferredWidth: Theme.compact ? -1 : 260
                        Layout.fillWidth: Theme.compact
                        text: AppSettings.aiModel
                        placeholderText: AppSettings.aiProvider === "openai" ? "llama3.2" : "claude-opus-5-5"
                        accessibleName: qsTr("Model")
                        inputMethodHints: Qt.ImhNoAutoUppercase | Qt.ImhNoPredictiveText
                        onEditingFinished: AppSettings.aiModel = text
                    }
                }
                ShellSettingRow {
                    visible: !root.aiLocal
                    title: qsTr("Address")
                    description: AppSettings.aiUnencrypted
                                 ? qsTr("Not encrypted: the notes sent to the AI and the key can be read on the network on the way to this address. Fine for a server at home; anywhere else use https.")
                                 : qsTr("Empty: the provider's own. A server of your own: e.g. http://192.168.1.10:11434/v1 (Ollama).")
                    BTextField {
                        objectName: "aiAddressSetting"
                        Layout.preferredWidth: Theme.compact ? -1 : 260
                        Layout.fillWidth: Theme.compact
                        text: AppSettings.aiBaseUrl
                        placeholderText: AppSettings.aiProvider === "openai" ? "https://api.openai.com/v1" : "https://api.anthropic.com"
                        accessibleName: qsTr("Address")
                        inputMethodHints: Qt.ImhUrlCharactersOnly | Qt.ImhNoAutoUppercase
                        onEditingFinished: AppSettings.aiBaseUrl = text
                    }
                }
                ShellSettingRow {
                    title: qsTr("Check")
                    description: root.aiLocal ? qsTr("Asks the model “Say OK.”. The first answer takes longer: the model is loaded into memory.")
                                               : qsTr("Asks the model “Say OK.” with these settings.")
                    BButton {
                        objectName: "aiTest"
                        size: "small"
                        iconName: "sparkles"
                        busy: Workspace.extensions.aiPending > 0
                        text: qsTr("Check")
                        onClicked: Workspace.extensions.testAi()
                    }
                }
                // Who answers a new conversation (WorkspaceChats::setDefaultPartner; docs/UI.md "AI
                // chat"): the assistant, an AI agent, an extension's chat command — this device's choice.
                ShellSettingRow {
                    objectName: "aiDefaultPartnerRow"
                    visible: root.aiPartners.length > 1 || AppSettings.aiDefaultPartner !== ""
                    title: qsTr("New conversations answered by")
                    description: AppSettings.aiDefaultPartner !== "" && Workspace.chats.defaultPartner === ""
                                 //: %1: an AI agent's or an extension's id that answers no more
                                 ? qsTr("“%1” is not set up on this device: the AI assistant answers until it is.").arg(AppSettings.aiDefaultPartner)
                                 : qsTr("Also for prompt links that name nobody and for new scheduled conversations. Each conversation can still be given to another.")
                    BButton {
                        id: defaultPartnerButton
                        objectName: "aiDefaultPartnerSetting"
                        size: "small"
                        variant: "secondary"
                        iconName: "sparkles"
                        text: Workspace.chats.partnerLabel(Workspace.chats.defaultPartner)
                        Accessible.name: qsTr("New conversations answered by %1").arg(defaultPartnerButton.text)
                        onClicked: defaultPartnerMenu.popup(defaultPartnerButton, 0, defaultPartnerButton.height)
                    }
                }
                // The AI chat's notifications (WorkspaceChats::setNotifyMode; docs/UI.md "AI chat").
                ShellSettingRow {
                    title: qsTr("Notify when the AI answers")
                    description: qsTr("A notification when a conversation is answered, fails or asks you something — never for one on screen. A click opens it.")
                    BSegmented {
                        objectName: "aiChatNotifySetting"
                        accessibleName: qsTr("Notify when the AI answers")
                        model: root.aiNotifyModes
                        currentValue: AppSettings.aiChatNotify
                        onActivated: (value) => AppSettings.aiChatNotify = "" + value
                    }
                }
                // A question rung as an alarm (AppSettings::aiQuestionAlarm; docs/UI.md "AI chat"): an AI
                // agent on another computer asking while the phone is in a pocket is heard.
                SettingSwitch {
                    objectName: "aiQuestionAlarmSetting"
                    text: qsTr("Ring like an alarm when the AI asks")
                    description: qsTr("A conversation's question — an AI agent on another computer asking while the phone is in your pocket — rings like an alarm for the alarms' ring time instead of one sound.")
                    checked: AppSettings.aiQuestionAlarm
                    onToggled: AppSettings.aiQuestionAlarm = checked
                }
                // An AI agent's notifications of its own (WorkspaceChats::notify: brulion_app_chat_notify;
                // docs/CLI.md "Conversations").
                SettingSwitch {
                    objectName: "aiAgentNotifySetting"
                    text: qsTr("Let AI agents send notifications")
                    description: qsTr("An agent tells you what you asked it to — “let me know when it is done” — with its name in the title: at most 10 an hour from one conversation. A click opens the conversation; each is kept under Notifications.")
                    checked: AppSettings.aiAgentNotify
                    onToggled: AppSettings.aiAgentNotify = checked
                }
                // The AI chat's conversations untouched for a while archived by themselves
                // (WorkspaceChats::setAutoArchiveDays, T3 Code's auto-settle; docs/UI.md "AI chat").
                ShellSettingRow {
                    title: qsTr("Archive conversations untouched for")
                    description: qsTr("Checked every hour on this device: not the pinned ones, nor those that run, ask you something, failed, are unread or have messages waiting. A toast offers Undo.")
                    BSegmented {
                        objectName: "aiChatAutoArchiveSetting"
                        accessibleName: qsTr("Archive conversations untouched for")
                        model: root.aiAutoArchiveChoices
                        currentValue: AppSettings.aiChatAutoArchive
                        onActivated: (value) => AppSettings.aiChatAutoArchive = "" + value
                    }
                }
            }

            // AI agents of the user's own (the Agent Client Protocol: shell/workspaceagents.h) that
            // answer in the AI chat: the programs this device may start, kept in its settings.
            SettingsGroup {
                id: agentsGroup
                objectName: "acpAgentsSettings"
                visible: AppSettings.acpAvailable
                heading: qsTr("AI agents")
                readonly property list<var> toolCallChoices: [{ value: "folded", text: qsTr("Folded") }, { value: "all", text: qsTr("Show all") }, { value: "hideFinished", text: qsTr("Hide finished") }, { value: "hideAll", text: qsTr("Hide all") }]

                // A brulion://pair link (the QR code of acp pair, opened by the camera): the pairing
                // dialog filled in, once — the user pairs.
                function takePairing(): void {
                    const url = AppController.routeText(root.route, "pairUrl")
                    if (url === "" || !AppSettings.acpAvailable)
                        return
                    hostAddressField.text = url
                    hostCodeField.text = AppController.routeText(root.route, "pairCode")
                    AppController.replaceRoute({ view: "settings", section: "ai" })
                    hostDialog.open()
                    pairScroll.start() // (the agents in view: the one paired appears there)
                }
                Component.onCompleted: agentsGroup.takePairing()
                Timer {
                    id: pairScroll
                    interval: 50
                    onTriggered: flick.contentY = Math.max(0, Math.min(agentsGroup.mapToItem(content, 0, 0).y + flick.margin,
                                                                       flick.contentHeight - flick.height))
                }
                Connections {
                    target: root
                    function onRouteChanged(): void {
                        agentsGroup.takePairing()
                    }
                }
                note: AppSettings.acpProgramsAvailable
                      ? qsTr("An AI agent on this computer (Claude Code, Codex, Gemini CLI …) can answer in the AI chat, with its own subscription. It asks before it changes a file or runs a command. Shared, it answers on your phone too.")
                      : qsTr("An AI agent on a computer of yours (Claude Code, Codex …) can answer here, with its own subscription: turn on Share agents with the phone there. In your tailnet it shows up below by itself; else pair it once with a code. Each change and command it makes waits for your yes.")

                Repeater {
                    model: AppSettings.acpAgents
                    delegate: ShellSettingRow {
                        id: agentRow
                        required property var modelData
                        readonly property string agentId: AppController.routeText(agentRow.modelData, "id")
                        readonly property string command: AppController.routeText(agentRow.modelData, "command")
                        readonly property bool remote: AppController.routeFlag(agentRow.modelData, "remote")
                        readonly property bool appAccess: AppController.routeFlag(agentRow.modelData, "app")
                        objectName: "acpAgentRow"
                        Layout.fillWidth: true
                        title: AppController.routeText(agentRow.modelData, "name")
                        // (With what Claude Code or Codex used: "Today 1.2 M tokens · ≈ 4.10 USD · 30 days ≈ 61 USD".)
                        description: AppController.routeText(agentRow.modelData, "summary")
                                     + (usageButton.summary !== "" ? "\n" + usageButton.summary : "")
                        // Claude Code's and Codex's subscription limits.
                        ChatAgentLimits {
                            objectName: "acpAgentLimits"
                            partner: agentRow.remote ? "" : "acp:" + agentRow.agentId
                        }
                        // What they used, from their own session logs: the dialog.
                        AgentUsageButton {
                            id: usageButton
                            partner: agentRow.remote ? "" : "acp:" + agentRow.agentId
                            onOpenRequested: (partner) => usageDialog.openFor(partner, agentRow.title)
                        }
                        BButton {
                            objectName: "acpAgentCheck"
                            size: "small"
                            variant: "secondary"
                            iconName: "sparkles"
                            text: qsTr("Check")
                            enabled: agentRow.remote || agentRow.command !== ""
                            onClicked: Workspace.chats.checkAgent(agentRow.agentId)
                        }
                        BButton {
                            objectName: "acpAgentEdit"
                            size: "small"
                            variant: "ghost"
                            iconName: "pencil"
                            text: qsTr("Edit…")
                            onClicked: agentDialog.edit(agentRow.agentId, agentRow.title, agentRow.command,
                                                        AppController.routeFlag(agentRow.modelData, "tools"),
                                                        agentRow.remote, agentRow.appAccess)
                        }
                        BIconButton {
                            objectName: "acpAgentRemove"
                            label: qsTr("Remove")
                            iconName: "trash-2"
                            onClicked: AppSettings.removeAcpAgent(agentRow.agentId)
                        }
                    }
                }
                // What an agent of this computer used (AgentUsageButton's Usage…).
                AgentUsageDialog {
                    id: usageDialog
                }
                // (Android: the notification of a foreground service while an agent on another
                // computer answers — docs/ANDROID.md "An AI agent on another computer".)
                PermissionRow {
                    objectName: "acpAgentNotifications"
                    visible: AppController.isAndroid
                    name: "notifications"
                    title: qsTr("Notifications")
                    description: qsTr("While an agent on another computer answers, a notification says so, with Stop; Brulion keeps fetching its answer with the screen off.")
                }
                // How an agent's tool calls show in the AI chat (AppSettings.chatToolCalls; ChatActivity).
                ShellSettingRow {
                    objectName: "chatToolCallsRow"
                    title: qsTr("Tool calls in chat")
                    description: qsTr("What an agent reads, runs and changes, under its answer. Folded is one line that opens on a tap; Hide finished keeps the failed ones.")
                    BSegmented {
                        objectName: "chatToolCallsSetting"
                        accessibleName: qsTr("Tool calls in chat")
                        model: agentsGroup.toolCallChoices
                        currentValue: AppSettings.chatToolCalls
                        onActivated: (value) => AppSettings.chatToolCalls = "" + value
                    }
                }
                ShellSettingRow {
                    title: qsTr("Add an agent")
                    description: qsTr("Who answers is chosen in each conversation of the AI chat.")
                    BButton {
                        id: addAgentButton
                        objectName: "acpAgentAdd"
                        size: "small"
                        iconName: "plus"
                        text: qsTr("Add")
                        busy: Workspace.chats.agentPairing
                        onClicked: addAgentMenu.popup(addAgentButton, 0, addAgentButton.height)
                    }
                }
                BMenu {
                    id: addAgentMenu
                    objectName: "acpAgentAddMenu"
                    Instantiator {
                        model: AppSettings.acpPresets()
                        delegate: BMenuItem {
                            id: presetItem
                            required property var modelData
                            objectName: "acpAgentPreset"
                            text: AppController.routeText(presetItem.modelData, "name")
                            hint: AppController.routeText(presetItem.modelData, "command")
                            onTriggered: AppSettings.addAcpAgent(AppController.routeText(presetItem.modelData, "id"))
                        }
                        onObjectAdded: (index, object) => addAgentMenu.insertItem(index, object as Item)
                        onObjectRemoved: (index, object) => addAgentMenu.removeItem(object as Item)
                    }
                    BMenuSeparator {
                        visible: AppSettings.acpProgramsAvailable
                    }
                    BMenuItem {
                        objectName: "acpAgentOwn"
                        visible: AppSettings.acpProgramsAvailable
                        text: qsTr("Another agent…")
                        hint: qsTr("Your own command")
                        onTriggered: {
                            const id = AppSettings.addAcpAgent("")
                            if (id !== "")
                                agentDialog.edit(id, qsTr("My agent"), "", true, false, false)
                        }
                    }
                    BMenuItem {
                        objectName: "acpAgentRemote"
                        text: qsTr("An agent on another computer…")
                        hint: qsTr("brulion-cli acp serve")
                        onTriggered: hostDialog.open()
                    }
                }
                // The agents other computers of the user offer in this notebook (AgentShare.offers:
                // their address in the tailnet, from .brulion/config.json): one tap adds one.
                Repeater {
                    model: Workspace.chats.share.offers
                    delegate: ShellSettingRow {
                        id: offerRow
                        required property var modelData
                        readonly property string url: AppController.routeText(offerRow.modelData, "url")
                        readonly property string agent: AppController.routeText(offerRow.modelData, "agent")
                        readonly property string host: AppController.routeText(offerRow.modelData, "host")
                        objectName: "acpOfferRow"
                        Layout.fillWidth: true
                        title: AppController.routeText(offerRow.modelData, "name")
                        description: qsTr("On %1 (%2)").arg(offerRow.host).arg(offerRow.url)
                        BButton {
                            objectName: "acpOfferAdd"
                            size: "small"
                            iconName: "plus"
                            text: qsTr("Add")
                            enabled: !Workspace.chats.agentPairing
                            onClicked: Workspace.chats.addOfferedAgent(offerRow.url, offerRow.agent)
                        }
                    }
                }
                // "Share agents with the phone" (AgentShare): this computer runs its agents for the
                // user's other devices while the app runs.
                SettingSwitch {
                    id: shareSwitch
                    objectName: "acpShareSwitch"
                    visible: Workspace.chats.share.available
                    text: qsTr("Share agents with the phone")
                    description: Workspace.chats.share.status
                    iconName: "smartphone"
                    checked: AppSettings.acpShare
                    onToggled: AppSettings.acpShare = shareSwitch.checked
                }
                ShellSettingRow {
                    objectName: "acpSharePairRow"
                    visible: Workspace.chats.share.available && AppSettings.acpShare
                    title: qsTr("Pair a device")
                    description: Workspace.chats.share.devices > 0
                                 ? qsTr("%n device(s) paired. Another one scans a code.", "", Workspace.chats.share.devices)
                                 : qsTr("A device outside your tailnet scans a code.")
                    BButton {
                        objectName: "acpSharePair"
                        size: "small"
                        iconName: "qr-code"
                        text: qsTr("Show code")
                        busy: Workspace.chats.share.pairing
                        enabled: Workspace.chats.share.state === "running"
                        onClicked: Workspace.chats.share.newPairing()
                    }
                    BButton {
                        objectName: "acpShareUnpair"
                        size: "small"
                        variant: "ghost"
                        visible: Workspace.chats.share.devices > 0
                        text: qsTr("Unpair all")
                        onClicked: Workspace.chats.share.unpairAll()
                    }
                }
                ShellSettingRow {
                    objectName: "acpShareAddressRow"
                    visible: Workspace.chats.share.available && AppSettings.acpShare
                    title: qsTr("Address")
                    description: Workspace.chats.share.unencrypted
                                 ? qsTr("Not encrypted on your network: fine at home. Tailscale encrypts it.")
                                 : qsTr("Empty: found by itself (Tailscale, else this computer's address).")
                    BTextField {
                        objectName: "acpShareAddress"
                        Layout.preferredWidth: Theme.compact ? -1 : 260
                        Layout.fillWidth: Theme.compact
                        text: AppSettings.acpShareAddress
                        placeholderText: Workspace.chats.share.automaticAddress !== ""
                                         ? Workspace.chats.share.automaticAddress : "http://192.168.1.10:8790"
                        accessibleName: qsTr("Address")
                        inputMethodHints: Qt.ImhUrlCharactersOnly | Qt.ImhNoAutoUppercase
                        onEditingFinished: AppSettings.acpShareAddress = text
                    }
                }
                SettingSwitch {
                    objectName: "acpShareTrust"
                    visible: Workspace.chats.share.available && AppSettings.acpShare
                             && (Workspace.chats.share.tailnet || !AppSettings.acpShareTrust)
                    text: qsTr("Pair my devices without a code")
                    description: Workspace.chats.share.owner !== ""
                                 ? qsTr("Devices of %1 in the tailnet: Tailscale vouches for them.").arg(Workspace.chats.share.owner)
                                 : qsTr("Your devices in the tailnet: Tailscale vouches for them.")
                    checked: AppSettings.acpShareTrust
                    onToggled: AppSettings.acpShareTrust = checked
                }
                Connections {
                    target: Workspace.chats.share
                    function onPairingChanged(): void {
                        if (Workspace.chats.share.pairCode !== "" && !shareCodeDialog.opened)
                            shareCodeDialog.open()
                    }
                }
                // A pairing code of this computer: its brulion://pair link as a QR code for the phone's
                // camera (Brulion opens the pairing filled in there), the code to type, until when.
                BDialog {
                    id: shareCodeDialog
                    objectName: "acpShareCodeDialog"
                    title: qsTr("Pair a device")
                    subtitle: qsTr("Scan it with the phone's camera: Brulion opens the pairing.")
                    iconName: "qr-code"
                    showReject: false
                    acceptText: qsTr("Close")
                    onClosed: Workspace.chats.share.closePairing()
                    QrCodeView {
                        objectName: "acpShareQr"
                        Layout.alignment: Qt.AlignHCenter
                        Layout.preferredWidth: Math.min(260, shareCodeDialog.availableWidth)
                        Layout.preferredHeight: Math.min(260, shareCodeDialog.availableWidth)
                        text: Workspace.chats.share.pairLink
                    }
                    BText {
                        objectName: "acpShareCode"
                        Layout.fillWidth: true
                        horizontalAlignment: Text.AlignHCenter
                        text: qsTr("Code %1 · valid until %2, once").arg(Workspace.chats.share.pairCode)
                                                                    .arg(Workspace.chats.share.pairExpires)
                    }
                    BText {
                        Layout.fillWidth: true
                        horizontalAlignment: Text.AlignHCenter
                        text: Workspace.chats.share.url
                        variant: "caption"
                        wrapMode: Text.WrapAnywhere
                    }
                }
                // A pairing without a code the computer did not take (not in its tailnet, another
                // user's device): the dialog with its address, for its code.
                Connections {
                    target: Workspace.chats
                    function onAgentHostNeedsCode(address: string): void {
                        hostAddressField.text = address
                        hostCodeField.text = ""
                        hostDialog.needsCode = true
                        hostDialog.open()
                    }
                }
                // Pairing with a computer that runs `brulion-cli acp serve` (WorkspaceAgents::pair):
                // its address and a code of its `acp pair` — none in the user's own tailnet; the
                // result comes as a toast.
                BDialog {
                    id: hostDialog
                    objectName: "acpHostDialog"
                    property bool needsCode: false
                    title: qsTr("An agent on another computer")
                    subtitle: hostDialog.needsCode
                              ? qsTr("That computer wants its code: Settings → AI agents → Pair a device there.")
                              : qsTr("On the computer: Settings → AI agents → Share agents with the phone. In your tailnet no code is needed.")
                    iconName: "sparkles"
                    acceptText: qsTr("Pair")
                    acceptEnabled: Js.trim(hostAddressField.text) !== "" && !Workspace.chats.agentPairing
                                   && (!hostDialog.needsCode || Js.trim(hostCodeField.text) !== "")
                    initialFocusItem: hostAddressField.text === "" ? hostAddressField : hostCodeField
                    onClosed: hostDialog.needsCode = false
                    onAccepted: {
                        Workspace.chats.pairAgentHost(hostAddressField.text, hostCodeField.text)
                        hostCodeField.text = ""
                    }
                    BText {
                        Layout.fillWidth: true
                        text: qsTr("Address")
                        variant: "label"
                    }
                    BTextField {
                        id: hostAddressField
                        objectName: "acpHostAddress"
                        Layout.fillWidth: true
                        placeholderText: "https://agent.example.com"
                        accessibleName: qsTr("Address")
                        inputMethodHints: Qt.ImhUrlCharactersOnly | Qt.ImhNoAutoUppercase | Qt.ImhNoPredictiveText
                    }
                    BText {
                        Layout.fillWidth: true
                        Layout.topMargin: Theme.space2
                        text: qsTr("Pairing code")
                        variant: "label"
                    }
                    BTextField {
                        id: hostCodeField
                        objectName: "acpHostCode"
                        Layout.fillWidth: true
                        placeholderText: hostDialog.needsCode ? "K7QM-2XRP" : qsTr("None in your tailnet")
                        accessibleName: qsTr("Pairing code")
                        inputMethodHints: Qt.ImhNoPredictiveText | Qt.ImhPreferUppercase
                    }
                    BText {
                        Layout.fillWidth: true
                        text: qsTr("Reach the computer only in your own network (a tailnet, a VPN): its agents run commands there for whoever is paired.")
                        variant: "caption"
                        wrapMode: Text.Wrap
                    }
                }
                BDialog {
                    id: agentDialog
                    objectName: "acpAgentDialog"
                    property string agentId
                    property bool remote
                    title: qsTr("AI agent")
                    subtitle: agentDialog.remote
                              ? qsTr("An agent on another computer: its program, its sign-in and Brulion's tools are that computer's.")
                              : qsTr("A program that speaks the Agent Client Protocol: it runs in the notebook's folder and signs in by itself.")
                    iconName: "sparkles"
                    acceptText: qsTr("Save")
                    acceptEnabled: Js.trim(agentNameField.text) !== ""
                    initialFocusItem: agentDialog.remote ? agentNameField : agentCommandField
                    function edit(id: string, name: string, command: string, tools: bool, remote: bool,
                                  app: bool): void {
                        agentDialog.agentId = id
                        agentDialog.remote = remote
                        agentNameField.text = name
                        agentCommandField.text = command
                        agentToolsSwitch.checked = tools
                        agentAppSwitch.checked = app
                        agentDialog.open()
                    }
                    onAccepted: {
                        AppSettings.setAcpAgentName(agentDialog.agentId, agentNameField.text)
                        if (!agentDialog.remote) {
                            AppSettings.setAcpAgentCommand(agentDialog.agentId, agentCommandField.text)
                            AppSettings.setAcpAgentTools(agentDialog.agentId, agentToolsSwitch.checked)
                        }
                        AppSettings.setAcpAgentApp(agentDialog.agentId, agentAppSwitch.checked)
                    }
                    BText {
                        Layout.fillWidth: true
                        text: qsTr("Name")
                        variant: "label"
                    }
                    BTextField {
                        id: agentNameField
                        objectName: "acpAgentName"
                        Layout.fillWidth: true
                        accessibleName: qsTr("Name")
                    }
                    BText {
                        Layout.fillWidth: true
                        Layout.topMargin: Theme.space2
                        visible: !agentDialog.remote
                        text: qsTr("Command")
                        variant: "label"
                    }
                    BTextField {
                        id: agentCommandField
                        objectName: "acpAgentCommand"
                        visible: !agentDialog.remote
                        Layout.fillWidth: true
                        placeholderText: "npx -y @agentclientprotocol/claude-agent-acp"
                        accessibleName: qsTr("Command")
                        inputMethodHints: Qt.ImhNoAutoUppercase | Qt.ImhNoPredictiveText
                    }
                    BText {
                        Layout.fillWidth: true
                        visible: !agentDialog.remote
                        text: qsTr("The program and its arguments, as in a terminal: npx -y @agentclientprotocol/claude-agent-acp, npx -y @agentclientprotocol/codex-acp, gemini --acp, opencode acp.")
                        variant: "caption"
                        wrapMode: Text.Wrap
                    }
                    SettingSwitch {
                        id: agentToolsSwitch
                        objectName: "acpAgentTools"
                        visible: !agentDialog.remote
                        Layout.topMargin: Theme.space2
                        text: qsTr("Brulion's tools")
                        description: qsTr("Its sessions get Brulion's MCP server (brulion-cli mcp): search, queries, tasks and journals of this notebook.")
                    }
                    // Live changes (docs/CLI.md "Live changes"): its tools get --app-control and a
                    // grant of this running app, which ends when the agent stops — for an agent on
                    // another computer its tools there, through that computer (acp serve's tunnel),
                    // answered in process (none in the browser).
                    SettingSwitch {
                        id: agentAppSwitch
                        objectName: "acpAgentApp"
                        visible: !agentDialog.remote || Qt.platform.os !== "wasm"
                        enabled: agentToolsSwitch.checked
                        text: qsTr("Let it change the app while it runs")
                        description: agentDialog.remote
                                     ? qsTr("Its tools on that computer may also change this app live while it answers (Luau, extensions for this run, the theme, settings, the window's items); the top bar shows what it changed, and you can undo all of it.")
                                     : qsTr("With Brulion's tools it may also change this running app live (Luau, extensions for this run, the theme, settings, the window's items); the top bar shows what it changed, and you can undo all of it.")
                    }
                }
            }

            // The user's other devices and what each may do on this one's threads (docs/CODE.md "The
            // user's devices and their threads", 5.; Workspace.chats.deviceAccess): on a computer
            // that shares its agents the devices paired with it (Unpair each), on a phone or in the
            // browser the devices of its computers. Drawn by Atrament (settingsAtrament): its rows
            // from devicesRows(). Agenci's "Manage devices" opens it.
            // Where the Devices group begins: a route's `group: "devices"` (Agenci's "Manage devices")
            // scrolls the page there.
            Item {
                id: devicesAnchor
                Layout.fillWidth: true
                implicitHeight: 0
                /// Kept at the group's top while the section's groups lay out (its place moves as they
                /// grow), until the user scrolls or five seconds pass.
                property bool following: false
                function takeRoute(): void {
                    devicesAnchor.following = AppController.routeText(root.route, "group") === "devices"
                    if (devicesAnchor.following) {
                        devicesFollow.restart()
                        devicesAnchor.scrollHere()
                    }
                }
                function scrollHere(): void {
                    if (devicesAnchor.following)
                        flick.contentY = Math.max(0, Math.min(devicesAnchor.mapToItem(content, 0, 0).y + flick.margin,
                                                              flick.contentHeight - flick.height))
                }
                Component.onCompleted: devicesAnchor.takeRoute()
                onYChanged: devicesAnchor.scrollHere()
                Timer {
                    id: devicesFollow
                    interval: 5000
                    onTriggered: devicesAnchor.following = false
                }
                Connections {
                    target: root
                    function onRouteChanged(): void {
                        devicesAnchor.takeRoute()
                    }
                }
                Connections {
                    target: flick
                    function onContentHeightChanged(): void {
                        devicesAnchor.scrollHere()
                    }
                    function onMovementStarted(): void {
                        devicesAnchor.following = false
                    }
                }
            }
            SettingsAtramentSlot {
                objectName: "devicesSettingsAtrament"
                visible: root.settingsAtrament && Workspace.chats.deviceAccess.length > 0
                active: root.settingsAtrament
                Layout.fillWidth: true
                settingsView: root
                heading: qsTr("Devices")
                note: root.devicesNote()
                rows: root.devicesRows(0)
            }
            SettingsGroup {
                id: devicesGroup
                objectName: "devicesSettings"
                visible: !root.settingsAtrament && Workspace.chats.deviceAccess.length > 0
                heading: qsTr("Devices")
                note: root.devicesNote()

                Repeater {
                    model: Workspace.chats.deviceAccess
                    delegate: ColumnLayout {
                        id: deviceRow
                        required property var modelData
                        required property int index
                        readonly property string deviceKey: AppController.routeText(deviceRow.modelData, "key")
                        readonly property string deviceKind: AppController.routeText(deviceRow.modelData, "kind")
                        readonly property string connection: AppController.routeText(deviceRow.modelData, "connection")
                        readonly property string deviceName: AppController.routeText(deviceRow.modelData, "name")
                        objectName: "deviceAccess_" + deviceRow.index
                        Layout.fillWidth: true
                        spacing: Theme.space2
                        // Its kind's icon, its name, its connection's dot and word (as Agenci shows it), Unpair.
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: Theme.space2
                            BIcon {
                                name: root.deviceIcon(deviceRow.deviceKind)
                                size: Theme.iconSize
                                color: Theme.fg
                            }
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 2
                                BText {
                                    Layout.fillWidth: true
                                    text: deviceRow.deviceName
                                    font.weight: Font.Medium
                                    wrapMode: Text.Wrap
                                }
                                RowLayout {
                                    spacing: 4
                                    Rectangle {
                                        implicitWidth: 6
                                        implicitHeight: 6
                                        radius: 3
                                        color: root.deviceDot(deviceRow.connection)
                                    }
                                    BText {
                                        text: root.deviceDescription(deviceRow.connection)
                                        variant: "caption"
                                        color: Theme.fgMuted
                                    }
                                }
                            }
                            BButton {
                                objectName: "deviceUnpair"
                                size: "small"
                                variant: "ghost"
                                textColor: Theme.dangerText
                                visible: AppController.routeFlag(deviceRow.modelData, "unpairs")
                                text: qsTr("Unpair")
                                onClicked: root.askUnpairDevice(deviceRow.deviceKey, deviceRow.deviceName)
                            }
                        }
                        // Its three scopes: in one line on a computer, a column of touch-high rows on
                        // a phone (nothing between them).
                        Flow {
                            Layout.fillWidth: true
                            spacing: Theme.compact ? 0 : Theme.space5
                            Repeater {
                                model: root.deviceScopeOptions
                                delegate: BCheckBox {
                                    id: scopeBox
                                    required property string value
                                    required text
                                    objectName: "deviceScope_" + scopeBox.value
                                    width: Theme.compact ? parent.width : implicitWidth
                                    checked: AppController.routeFlag(deviceRow.modelData, scopeBox.value)
                                    onToggled: Workspace.chats.setDeviceScope(deviceRow.deviceKey, scopeBox.value, scopeBox.checked)
                                }
                            }
                        }
                    }
                }
            }

            // Code mode (docs/CODE.md): projects and AI agents' threads as in T3 Code — the mode, the
            // editor "Open in editor" starts, where new worktrees go. This device's.
            SettingsGroup {
                id: codeGroup
                objectName: "codeSettings"
                visible: AppSettings.acpAvailable
                readonly property list<var> editors: Workspace.projects.editors
                readonly property list<var> cleanupChoices: [{ value: "never", text: qsTr("Never") }, { value: "merged", text: qsTr("Merged") }, { value: "7", text: qsTr("A week") }, { value: "30", text: qsTr("30 days") }]
                /// An editor's name of CodeProjects.editors (its id when it is not there).
                function editorName(id: string): string {
                    for (let i = 0; i < codeGroup.editors.length; ++i)
                        if (AppController.routeText(codeGroup.editors[i], "id") === id)
                            return AppController.routeText(codeGroup.editors[i], "name")
                    return id
                }
                heading: qsTr("Code mode")
                note: qsTr("Projects — folders of this computer — and AI agents' threads in them, as in T3 Code: each thread in the project's folder or a git worktree of its own, with its changes, a terminal, commits and pull requests. Its threads are kept as pages in AI/, never in the journal.")
                ShellSettingRow {
                    title: qsTr("Mode")
                    description: qsTr("Also on the rail's top button and in the palette (“Code mode”, “Notes mode”).")
                    BSegmented {
                        objectName: "appModeSetting"
                        accessibleName: qsTr("Mode")
                        model: [{ value: "notes", text: qsTr("Notes") }, { value: "code", text: qsTr("Code") }]
                        currentValue: AppSettings.appMode
                        onActivated: (value) => AppSettings.appMode = "" + value
                    }
                }
                // "Open in…": the editors of this computer, the preferred one, a command of the user's.
                ShellSettingRow {
                    title: qsTr("Open in")
                    description: qsTr("The editor Ctrl+O and the header's button open a thread's folder in: one found on this computer, the custom command below or the file manager.")
                    BButton {
                        id: editorButton
                        objectName: "codePreferredEditorSetting"
                        size: "small"
                        variant: "secondary"
                        iconName: "code"
                        text: codeGroup.editorName(Workspace.projects.effectiveEditor)
                        Accessible.name: qsTr("Open in: %1").arg(editorButton.text)
                        onClicked: {
                            Workspace.projects.rescanEditors()
                            editorMenu.popup(editorButton, 0, editorButton.height)
                        }
                        BMenu {
                            id: editorMenu
                            Instantiator {
                                model: Workspace.projects.editors
                                delegate: BMenuItem {
                                    id: editorItem
                                    required property var modelData
                                    readonly property string editorId: AppController.routeText(editorItem.modelData, "id")
                                    text: AppController.routeText(editorItem.modelData, "name")
                                    checkable: true
                                    checked: Workspace.projects.effectiveEditor === editorItem.editorId
                                    onTriggered: Workspace.projects.preferredEditor = editorItem.editorId
                                }
                                onObjectAdded: (index, object) => editorMenu.insertItem(index, object as Item)
                                onObjectRemoved: (index, object) => editorMenu.removeItem(object as Item)
                            }
                        }
                    }
                }
                ShellSettingRow {
                    title: qsTr("Custom editor command")
                    description: qsTr("Run with the folder or file after it, as “Custom command” of Open in: code -n, emacsclient -c… Empty: none.")
                    BTextField {
                        objectName: "codeEditorSetting"
                        Layout.preferredWidth: Theme.compact ? -1 : 260
                        Layout.fillWidth: Theme.compact
                        text: Workspace.projects.editorCommand
                        placeholderText: "code -n"
                        accessibleName: qsTr("Custom editor command")
                        inputMethodHints: Qt.ImhNoAutoUppercase | Qt.ImhNoPredictiveText
                        onEditingFinished: Workspace.projects.editorCommand = text
                    }
                }
                ShellSettingRow {
                    title: qsTr("New threads work")
                    description: qsTr("Unless the project's own settings say otherwise; “As t3.json says”: a project's t3.json (defaultThreadEnvMode), else Local.")
                    BSegmented {
                        objectName: "codeNewThreadEnvSetting"
                        accessibleName: qsTr("New threads work")
                        model: [{ value: "", text: qsTr("As t3.json says") }, { value: "local", text: qsTr("Local") },
                                { value: "worktree", text: qsTr("New worktree") }]
                        currentValue: Workspace.projects.newThreadEnvDefault
                        onActivated: (value) => Workspace.projects.newThreadEnvDefault = "" + value
                    }
                }
                ShellSettingRow {
                    title: qsTr("Branch prefix")
                    description: qsTr("The start of a new worktree's branch: %1fix-the-cart. Empty: none.").arg(Workspace.projects.branchPrefix)
                    BTextField {
                        objectName: "codeBranchPrefixSetting"
                        Layout.preferredWidth: Theme.compact ? -1 : 160
                        Layout.fillWidth: Theme.compact
                        text: Workspace.projects.branchPrefix
                        placeholderText: "brulion/"
                        accessibleName: qsTr("Branch prefix")
                        inputMethodHints: Qt.ImhNoAutoUppercase | Qt.ImhNoPredictiveText
                        onEditingFinished: {
                            Workspace.projects.branchPrefix = text
                            text = Workspace.projects.branchPrefix // (one a branch cannot have: the one before)
                        }
                    }
                }
                // T3 Code's branch naming modes: the AI's name with a type, and the user's rules for it.
                SettingSwitch {
                    objectName: "codeSemanticBranchesSetting"
                    text: qsTr("Branch names with a type")
                    description: qsTr("The AI starts a new worktree's branch name with what the work is: %1fix/the-cart, %1feat/dark-mode.").arg(Workspace.projects.branchPrefix)
                    checked: Workspace.projects.semanticBranches
                    onToggled: Workspace.projects.semanticBranches = checked
                }
                ShellSettingRow {
                    title: qsTr("Rules for branch names")
                    description: qsTr("What the AI follows when it names a new worktree's branch, e.g. “in English, the issue number first”.")
                    BTextField {
                        objectName: "codeBranchInstructionsSetting"
                        Layout.preferredWidth: Theme.compact ? -1 : 220
                        Layout.fillWidth: Theme.compact
                        text: Workspace.projects.branchInstructions
                        accessibleName: qsTr("Rules for branch names")
                        onEditingFinished: Workspace.projects.branchInstructions = text
                    }
                }
                ShellSettingRow {
                    title: qsTr("Worktrees of deleted threads")
                    description: qsTr("When a thread with a worktree of its own goes to the trash and no other thread uses it. Its branch always stays; “Delete” asks when the worktree has uncommitted changes.")
                    BSegmented {
                        objectName: "codeDeletedWorktreesSetting"
                        accessibleName: qsTr("Worktrees of deleted threads")
                        model: [{ value: "ask", text: qsTr("Ask") }, { value: "delete", text: qsTr("Delete") },
                                { value: "keep", text: qsTr("Keep") }]
                        currentValue: Workspace.projects.deletedWorktrees
                        onActivated: (value) => Workspace.projects.deletedWorktrees = "" + value
                    }
                }
                ShellSettingRow {
                    title: qsTr("Worktrees")
                    description: qsTr("Where a thread's own git worktree goes: a folder per project in it. Empty: %1.").arg("~/.brulion/worktrees")
                    BTextField {
                        objectName: "codeWorktreesSetting"
                        Layout.preferredWidth: Theme.compact ? -1 : 260
                        Layout.fillWidth: Theme.compact
                        text: Workspace.projects.worktreesRoot
                        accessibleName: qsTr("Worktrees")
                        inputMethodHints: Qt.ImhNoAutoUppercase | Qt.ImhNoPredictiveText
                        onEditingFinished: Workspace.projects.worktreesRoot = text
                    }
                }
                ShellSettingRow {
                    title: qsTr("Cloned repositories")
                    description: qsTr("Where “Clone a repository…” puts a repository unless you choose another folder: a folder of its name in it. Empty: %1.").arg("~/.brulion/projects")
                    BTextField {
                        objectName: "codeClonesSetting"
                        Layout.preferredWidth: Theme.compact ? -1 : 260
                        Layout.fillWidth: Theme.compact
                        text: Workspace.projects.clonesRoot
                        accessibleName: qsTr("Cloned repositories")
                        inputMethodHints: Qt.ImhNoAutoUppercase | Qt.ImhNoPredictiveText
                        onEditingFinished: Workspace.projects.clonesRoot = text
                    }
                }
                // Threads untouched for a while settled by themselves (CodeThreads, T3 Code's
                // auto-settle; docs/CODE.md "Settling and snoozing").
                ShellSettingRow {
                    title: qsTr("Settle threads untouched for")
                    description: qsTr("Checked every hour on this device: not those that run, ask you something, failed, are unread, have messages waiting or say “Never settle by itself”. Settling ends their idle terminals and runs their “When the thread settles” scripts. A toast offers Undo.")
                    BSegmented {
                        objectName: "codeAutoSettleSetting"
                        accessibleName: qsTr("Settle threads untouched for")
                        model: root.aiAutoArchiveChoices
                        currentValue: AppSettings.codeAutoSettle
                        onActivated: (value) => AppSettings.codeAutoSettle = "" + value
                    }
                }
                ShellSettingRow {
                    title: qsTr("Remove the worktrees of settled threads")
                    description: qsTr("Only a worktree without uncommitted changes that no active thread uses; its branch and commits stay, and a toast offers Undo. “Merged”: once its pull request is merged (with the GitHub CLI).")
                    BSegmented {
                        objectName: "codeWorktreeCleanupSetting"
                        accessibleName: qsTr("Remove the worktrees of settled threads")
                        model: codeGroup.cleanupChoices
                        currentValue: AppSettings.codeWorktreeCleanup
                        onActivated: (value) => AppSettings.codeWorktreeCleanup = "" + value
                    }
                }
                ShellSettingRow {
                    title: qsTr("Remove worktrees untouched for")
                    description: qsTr("Whatever their threads, settled or not: a worktree without uncommitted changes, no agent working in it and no message in its threads for so long. Its branch and commits stay, and a toast offers Undo.")
                    BSegmented {
                        objectName: "codeWorktreeIdleSetting"
                        accessibleName: qsTr("Remove worktrees untouched for")
                        model: [{ value: "never", text: qsTr("Never") }, { value: "30", text: qsTr("30 days") },
                                { value: "90", text: qsTr("90 days") }]
                        currentValue: AppSettings.codeWorktreeIdle
                        onActivated: (value) => AppSettings.codeWorktreeIdle = "" + value
                    }
                }
                // Experimental: terminals drawn by Atrament, Brulion's own UI framework
                // (docs/CODE-TERMINAL.md "Drawn by Atrament", docs/ATRAMENT.md M3).
                SettingSwitch {
                    objectName: "codeTerminalAtramentSetting"
                    visible: TerminalRegistry.atramentAvailable && !AppSettings.atramentPaused
                    text: qsTr("Draw terminals with Atrament")
                    description: qsTr("Experimental: Brulion's own renderer draws the terminal on the graphics card instead of Qt. Keys, the mouse and selection work as before.")
                    checked: AppSettings.terminalAtrament
                    onToggled: AppSettings.terminalAtrament = checked
                }
            }

            // Scheduled conversations (shell/chatschedules.h): kept on this device per notebook.
            ShellChatSchedules {}

            // The remote MCP server for claude.ai and ChatGPT (desktop: AppController.mcpServer,
            // shell/mcpserversupervisor.h; docs/CLI.md "Remote MCP server"): `brulion-cli mcp
            // serve` in the background while Brulion runs, for the notebook open now; its password
            // stays in the app's secrets.
            SettingsGroup {
                id: mcpGroup
                objectName: "mcpServerSettings"
                visible: AppController.mcpServer.available
                heading: qsTr("claude.ai and ChatGPT")
                note: qsTr("Their apps can search and change this notebook while Brulion runs.")

                readonly property string serverState: AppController.mcpServer.state
                readonly property string endpoint: AppController.mcpServer.endpoint

                SettingSwitch {
                    objectName: "mcpServerSetting"
                    text: qsTr("Connector server")
                    description: mcpGroup.serverState === "running" ? qsTr("Running.")
                                 : mcpGroup.serverState === "starting" ? qsTr("Starting…")
                                 : mcpGroup.serverState === "waiting" ? qsTr("Stopped: %1 Starting it again…").arg(AppController.mcpServer.error)
                                 : mcpGroup.serverState === "failed" ? qsTr("Not running: %1").arg(AppController.mcpServer.error)
                                 : qsTr("Off.")
                    iconName: "server"
                    checked: AppSettings.mcpServerEnabled
                    onToggled: AppSettings.mcpServerEnabled = checked
                }
                ShellSettingRow {
                    objectName: "mcpServerAddressRow"
                    visible: mcpGroup.endpoint !== ""
                    title: qsTr("Connector URL")
                    description: AppController.mcpServer.reachable
                                 ? qsTr("claude.ai: Settings → Connectors → Add custom connector. ChatGPT: Developer mode → Create app.")
                                 : qsTr("Only this computer reaches it: set a public https address below.")
                    BText {
                        objectName: "mcpServerEndpoint"
                        Layout.maximumWidth: Theme.compact ? -1 : 320
                        text: mcpGroup.endpoint
                        variant: "mono"
                        elide: Text.ElideMiddle
                    }
                    BButton {
                        objectName: "mcpServerCopy"
                        size: "small"
                        variant: "secondary"
                        iconName: "copy"
                        text: qsTr("Copy")
                        onClicked: {
                            if (AppController.mcpServer.copy(mcpGroup.endpoint))
                                AppController.toast(qsTr("Copied."), "success")
                        }
                    }
                }
                ShellSettingRow {
                    title: qsTr("Password")
                    description: AppSettings.hasMcpServerPassword ? qsTr("Set. You type it when an app connects.")
                                                                  : qsTr("Needed: at least 8 characters, typed when an app connects.")
                    BTextField {
                        id: mcpPasswordField
                        objectName: "mcpServerPassword"
                        Layout.preferredWidth: Theme.compact ? -1 : 260
                        Layout.fillWidth: Theme.compact
                        echoMode: TextInput.Password
                        placeholderText: AppSettings.hasMcpServerPassword ? "••••••••" : qsTr("New password")
                        accessibleName: qsTr("Password")
                        inputMethodHints: Qt.ImhNoAutoUppercase | Qt.ImhNoPredictiveText | Qt.ImhSensitiveData
                        onEditingFinished: {
                            if (mcpPasswordField.text === "")
                                return
                            if (AppSettings.setMcpServerPassword(mcpPasswordField.text)) {
                                mcpPasswordField.errorText = ""
                                AppController.toast(qsTr("The password is saved on this device."), "success")
                            } else {
                                mcpPasswordField.errorText = qsTr("At least 8 characters.")
                            }
                            mcpPasswordField.text = ""
                        }
                    }
                }
                ShellSettingRow {
                    title: qsTr("Public address")
                    description: qsTr("An https address that reaches the port, e.g. from tailscale funnel %1.").arg(AppSettings.mcpServerPort)
                    BTextField {
                        objectName: "mcpServerPublicUrl"
                        Layout.preferredWidth: Theme.compact ? -1 : 260
                        Layout.fillWidth: Theme.compact
                        text: AppSettings.mcpServerPublicUrl
                        placeholderText: "https://notes.example.com"
                        accessibleName: qsTr("Public address")
                        inputMethodHints: Qt.ImhUrlCharactersOnly | Qt.ImhNoAutoUppercase
                        onEditingFinished: AppSettings.mcpServerPublicUrl = text
                    }
                }
                ShellSettingRow {
                    title: qsTr("Port")
                    description: qsTr("Where it listens on this computer (127.0.0.1).")
                    BTextField {
                        id: mcpPortField
                        objectName: "mcpServerPort"
                        Layout.preferredWidth: Theme.compact ? -1 : 120
                        Layout.fillWidth: Theme.compact
                        text: "" + AppSettings.mcpServerPort
                        accessibleName: qsTr("Port")
                        inputMethodHints: Qt.ImhDigitsOnly
                        validator: IntValidator { bottom: 1024; top: 65535 }
                        onEditingFinished: {
                            AppSettings.mcpServerPort = Js.parseInt(mcpPortField.text)
                            mcpPortField.text = "" + AppSettings.mcpServerPort
                        }
                    }
                }
                SettingSwitch {
                    objectName: "mcpServerReadOnly"
                    text: qsTr("Only reading")
                    description: qsTr("The apps can search and read, never change a note.")
                    checked: AppSettings.mcpServerReadOnly
                    onToggled: AppSettings.mcpServerReadOnly = checked
                }
                // What it did lately: one line per request (the event log has them too).
                ShellSettingRow {
                    objectName: "mcpServerLogRow"
                    visible: AppController.mcpServer.log.length > 0
                    title: qsTr("Requests")
                    description: qsTr("Its last lines; also in the event log.")
                    BButton {
                        size: "small"
                        variant: "ghost"
                        iconName: mcpLog.visible ? "chevron-up" : "chevron-down"
                        text: mcpLog.visible ? qsTr("Hide") : qsTr("Show")
                        onClicked: mcpLog.visible = !mcpLog.visible
                    }
                }
                BText {
                    id: mcpLog
                    objectName: "mcpServerLog"
                    Layout.fillWidth: true
                    visible: false
                    variant: "mono"
                    font.pixelSize: Theme.textSm
                    wrapMode: Text.WrapAnywhere
                    textFormat: Text.PlainText
                    text: Js.joinNonEmpty(AppController.mcpServer.log, "\n")
                }
            }

            // Speech recognition on this device for voice notes (qml/media/MediaSpeechSettings).
            MediaSpeechSettings {}
        }
    }

    Component {
        id: remindersSection
        SettingsGroup {
            heading: qsTr("Reminders")
            note: AppController.isWasm
                  ? qsTr("In the browser, reminders appear only while Brulion is open in a tab or as an installed app.")
                  : AppController.isAndroid
                    ? qsTr("Reminders and alarms are scheduled in Android and ring even when Brulion is closed.")
                    : qsTr("Reminders appear as system notifications while Brulion runs (also in the tray).")

            SettingSwitch {
                text: qsTr("Reminders and alarms")
                description: qsTr("Notify me about ⏰ reminders and ring ⏰! alarms.")
                iconName: "bell"
                checked: AppSettings.remindersEnabled
                onToggled: AppSettings.remindersEnabled = checked
            }
            PermissionRow {
                visible: AppController.isAndroid || (AppController.isWasm && AppController.permissions.notificationsSupported)
                name: "notifications"
                title: qsTr("Notifications")
                description: qsTr("Needed to show reminders.")
            }
            PermissionRow {
                visible: AppController.permissions.exactAlarmsNeeded === true
                name: "exactAlarms"
                title: qsTr("Exact alarms")
                description: qsTr("Without it Android may deliver reminders a few minutes late.")
            }
            PermissionRow {
                visible: AppController.permissions.fullScreenNeeded === true
                name: "fullScreenAlarms"
                title: qsTr("Alarms over the lock screen")
                description: qsTr("Lets an alarm show its full screen like a clock app.")
            }
            ReminderSoundSetting {
                kind: "reminder"
                title: qsTr("Reminder sound")
            }
            ReminderSoundSetting {
                kind: "alarm"
                title: qsTr("Alarm sound")
            }
            ShellSettingRow {
                visible: ReminderSounds.systemSettings
                title: qsTr("System notification settings")
                description: qsTr("Sound, vibration and Do Not Disturb of Brulion's notifications in Android — when a sound does not play as chosen here.")
                BButton {
                    objectName: "reminderSystemSettings"
                    size: "small"
                    text: qsTr("Reminders")
                    onClicked: ReminderSounds.openSystemSettings("reminder")
                }
                BButton {
                    objectName: "alarmSystemSettings"
                    size: "small"
                    text: qsTr("Alarms")
                    onClicked: ReminderSounds.openSystemSettings("alarm")
                }
            }
            ShellSettingRow {
                title: qsTr("Snooze")
                description: qsTr("How long “Snooze” postpones a reminder.")
                BSegmented {
                    accessibleName: qsTr("Snooze")
                    model: [{ value: 5, text: qsTr("%1 min").arg(5) }, { value: 10, text: qsTr("%1 min").arg(10) },
                            { value: 15, text: qsTr("%1 min").arg(15) }, { value: 30, text: qsTr("%1 min").arg(30) }]
                    currentValue: AppSettings.snoozeMinutes
                    onActivated: (value) => AppSettings.snoozeMinutes = value
                }
            }
            ShellSettingRow {
                title: qsTr("Alarms ring for")
                description: qsTr("An alarm stops by itself after this time.")
                BSegmented {
                    accessibleName: qsTr("Alarms ring for")
                    model: [{ value: 1, text: qsTr("%1 min").arg(1) }, { value: 5, text: qsTr("%1 min").arg(5) },
                            { value: 10, text: qsTr("%1 min").arg(10) }, { value: 15, text: qsTr("%1 min").arg(15) }]
                    currentValue: AppSettings.alarmRingMinutes
                    onActivated: (value) => AppSettings.alarmRingMinutes = value
                }
            }
            SettingSwitch {
                text: qsTr("Show missed reminders")
                description: qsTr("Reminders that were due while the device was off appear when Brulion starts.")
                checked: AppSettings.notifyMissed
                onToggled: AppSettings.notifyMissed = checked
            }
            // Android: the periodic background check of the notes (docs/ANDROID.md "Checking notes
            // in the background") — reminders added on another device ring without opening Brulion.
            ShellSettingRow {
                id: backgroundCheckRow
                objectName: "backgroundCheckRow"
                visible: AppController.isAndroid
                property int minutes: AppSettings.value("reminders/backgroundCheckMinutes", 30)
                // The last check (Workspace.reminders.backgroundCheckStatus(): { when, ok, sync,
                // reminders }), read when shown.
                property var last: ({})
                onVisibleChanged: if (visible) last = Workspace.reminders.backgroundCheckStatus()
                Component.onCompleted: if (visible) last = Workspace.reminders.backgroundCheckStatus()
                title: qsTr("Check notes in the background")
                readonly property string lastWhen: AppController.routeText(last, "when")
                readonly property int lastCount: AppController.routeInt(last, "reminders", 0)
                readonly property bool lastOk: AppController.routeFlag(last, "ok")
                readonly property bool lastSyncFailed: AppController.routeText(last, "sync") === "failed"
                description: root.backgroundCheckNote(backgroundCheckRow.minutes, backgroundCheckRow.lastWhen, backgroundCheckRow.lastCount,
                                                      backgroundCheckRow.lastOk, backgroundCheckRow.lastSyncFailed)
                BSegmented {
                    objectName: "backgroundCheckInterval"
                    accessibleName: qsTr("Check notes in the background")
                    model: root.backgroundCheckOptions
                    currentValue: backgroundCheckRow.minutes
                    enabled: AppSettings.remindersEnabled
                    onActivated: (value) => {
                        AppSettings.setValue("reminders/backgroundCheckMinutes", value)
                        backgroundCheckRow.minutes = value
                    }
                }
            }
            ShellSettingRow {
                title: qsTr("Test")
                description: qsTr("Check that notifications get through.")
                BButton {
                    text: qsTr("Send a test notification")
                    iconName: "bell-ring"
                    onClicked: AppController.sendTestNotification()
                }
            }
        }
    }

    // Drawn by Atrament (settingsAtrament): the Reminders group's rows, its sounds' logic from two
    // ReminderSoundSettings not shown (their modes, summaries, the menu of sounds, the sample).
    Component {
        id: remindersAtramentSection
        ColumnLayout {
            id: remindersHost
            spacing: 0
            ReminderSoundSetting {
                id: reminderSoundLogic
                visible: false
                kind: "reminder"
                title: qsTr("Reminder sound")
            }
            ReminderSoundSetting {
                id: alarmSoundLogic
                visible: false
                kind: "alarm"
                title: qsTr("Alarm sound")
            }
            Connections {
                target: root
                function onReminderSoundRequested(key: string, value: string, group: Item, x: int, y: int): void {
                    remindersHost.soundAction(key, value, group, x, y)
                }
            }
            /// A sound's mode, its ringtone or its sample asked for.
            function soundAction(key: string, value: string, group: Item, x: int, y: int): void {
                if (key === "reminderSound")
                    reminderSoundLogic.selectModeAt(value, group, x, y)
                else if (key === "alarmSound")
                    alarmSoundLogic.selectModeAt(value, group, x, y)
                else if (key === "chooseRingtone:reminder")
                    reminderSoundLogic.chooseSoundAt(group, x, y)
                else if (key === "chooseRingtone:alarm")
                    alarmSoundLogic.chooseSoundAt(group, x, y)
                else if (key === "playSample:reminder")
                    ReminderSounds.preview("reminder")
                else if (key === "playSample:alarm")
                    ReminderSounds.preview("alarm")
            }
            // The extras of the rows (lists made by bindings: a list made by a call and passed to
            // another call later does not compile).
            readonly property list<var> allowNotifications: [{ key: "allow:notifications", text: qsTr("Allow") }]
            readonly property list<var> allowExactAlarms: [{ key: "allow:exactAlarms", text: qsTr("Allow") }]
            readonly property list<var> allowFullScreen: [{ key: "allow:fullScreenAlarms", text: qsTr("Allow") }]
            readonly property list<var> reminderSoundButtons: [
                { key: "chooseRingtone:reminder", icon: "music", text: qsTr("Choose ringtone…") },
                { key: "playSample:reminder", icon: "play", label: qsTr("Play sample") }
            ]
            readonly property list<var> reminderSampleOnly: [{ key: "playSample:reminder", icon: "play", label: qsTr("Play sample") }]
            readonly property list<var> alarmSoundButtons: [
                { key: "chooseRingtone:alarm", icon: "music", text: qsTr("Choose ringtone…") },
                { key: "playSample:alarm", icon: "play", label: qsTr("Play sample") }
            ]
            readonly property list<var> alarmSampleOnly: [{ key: "playSample:alarm", icon: "play", label: qsTr("Play sample") }]
            readonly property list<var> alarmsSystemButton: [{ key: "systemSettings:alarm", text: qsTr("Alarms") }]
            /// The background check's last run (read when the group is made).
            property string lastCheckWhen
            property int lastCheckCount: 0
            property bool lastCheckOk: false
            property bool lastCheckSyncFailed: false
            MapHolder { id: lastCheck }
            Component.onCompleted: {
                if (!AppController.isAndroid)
                    return
                lastCheck.map = Workspace.reminders.backgroundCheckStatus()
                remindersHost.lastCheckWhen = AppController.routeText(lastCheck.map, "when")
                remindersHost.lastCheckCount = AppController.routeInt(lastCheck.map, "reminders", 0)
                remindersHost.lastCheckOk = AppController.routeFlag(lastCheck.map, "ok")
                remindersHost.lastCheckSyncFailed = AppController.routeText(lastCheck.map, "sync") === "failed"
            }
            function remindersRows(): list<var> {
                // (Plain values first; each row's object made at its call.)
                const checkNote = root.backgroundCheckNote(root.backgroundCheckMinutes, remindersHost.lastCheckWhen, remindersHost.lastCheckCount,
                                                           remindersHost.lastCheckOk, remindersHost.lastCheckSyncFailed)
                const notifications = AppController.routeFlag(AppController.permissions, "notifications")
                const exact = AppController.routeFlag(AppController.permissions, "exactAlarms")
                const fullScreen = AppController.routeFlag(AppController.permissions, "fullScreenAlarms")
                const reminderMode = "" + reminderSoundLogic.mode
                const reminderSummary = "" + reminderSoundLogic.summary
                const reminderCustom = reminderSoundLogic.offersCustom === true
                const alarmMode = "" + alarmSoundLogic.mode
                const alarmSummary = "" + alarmSoundLogic.summary
                const alarmCustom = alarmSoundLogic.offersCustom === true
                let rows = root.noSettingRows
                rows = Js.appended(rows, { key: "remindersEnabled", kind: "switch", title: qsTr("Reminders and alarms"),
                                           description: qsTr("Notify me about ⏰ reminders and ring ⏰! alarms."), icon: "bell",
                                           on: AppSettings.remindersEnabled })
                if (AppController.isAndroid || (AppController.isWasm && AppController.permissions.notificationsSupported))
                    rows = Js.appended(rows, { key: "permission:notifications", kind: "badge", title: qsTr("Notifications"),
                                               description: qsTr("Needed to show reminders."),
                                               text: notifications ? qsTr("Allowed") : qsTr("Not allowed"),
                                               tone: notifications ? "success" : "warning",
                                               extras: notifications ? root.noSettingRows : remindersHost.allowNotifications })
                if (AppController.permissions.exactAlarmsNeeded === true)
                    rows = Js.appended(rows, { key: "permission:exactAlarms", kind: "badge", title: qsTr("Exact alarms"),
                                               description: qsTr("Without it Android may deliver reminders a few minutes late."),
                                               text: exact ? qsTr("Allowed") : qsTr("Not allowed"), tone: exact ? "success" : "warning",
                                               extras: exact ? root.noSettingRows : remindersHost.allowExactAlarms })
                if (AppController.permissions.fullScreenNeeded === true)
                    rows = Js.appended(rows, { key: "permission:fullScreenAlarms", kind: "badge", title: qsTr("Alarms over the lock screen"),
                                               description: qsTr("Lets an alarm show its full screen like a clock app."),
                                               text: fullScreen ? qsTr("Allowed") : qsTr("Not allowed"), tone: fullScreen ? "success" : "warning",
                                               extras: fullScreen ? root.noSettingRows : remindersHost.allowFullScreen })
                rows = Js.appended(rows, { key: "reminderSound", kind: "choice", title: qsTr("Reminder sound"), description: reminderSummary,
                                           options: reminderSoundLogic.modeRows, value: reminderMode,
                                           extras: reminderCustom ? remindersHost.reminderSoundButtons : remindersHost.reminderSampleOnly })
                rows = Js.appended(rows, { key: "alarmSound", kind: "choice", title: qsTr("Alarm sound"), description: alarmSummary,
                                           options: alarmSoundLogic.modeRows, value: alarmMode,
                                           extras: alarmCustom ? remindersHost.alarmSoundButtons : remindersHost.alarmSampleOnly })
                if (ReminderSounds.systemSettings)
                    rows = Js.appended(rows, { key: "systemSettings:reminder", kind: "button", title: qsTr("System notification settings"),
                                               description: qsTr("Sound, vibration and Do Not Disturb of Brulion's notifications in Android — when a sound does not play as chosen here."),
                                               text: qsTr("Reminders"), extras: remindersHost.alarmsSystemButton })
                rows = Js.appended(rows, { key: "snoozeMinutes", kind: "choice", title: qsTr("Snooze"),
                                           description: qsTr("How long “Snooze” postpones a reminder."),
                                           options: root.snoozeOptions, value: AppSettings.snoozeMinutes })
                rows = Js.appended(rows, { key: "alarmRingMinutes", kind: "choice", title: qsTr("Alarms ring for"),
                                           description: qsTr("An alarm stops by itself after this time."),
                                           options: root.alarmRingOptions, value: AppSettings.alarmRingMinutes })
                rows = Js.appended(rows, { key: "notifyMissed", kind: "switch", title: qsTr("Show missed reminders"),
                                           description: qsTr("Reminders that were due while the device was off appear when Brulion starts."),
                                           on: AppSettings.notifyMissed })
                // Android: the periodic background check of the notes (docs/ANDROID.md "Checking
                // notes in the background"), faded while reminders are off.
                if (AppController.isAndroid)
                    rows = Js.appended(rows, { key: "backgroundCheckMinutes", kind: "choice", title: qsTr("Check notes in the background"),
                                               description: checkNote, options: root.backgroundCheckOptions,
                                               value: root.backgroundCheckMinutes, disabled: !AppSettings.remindersEnabled })
                rows = Js.appended(rows, { key: "testNotification", kind: "button", title: qsTr("Test"),
                                           description: qsTr("Check that notifications get through."),
                                           text: qsTr("Send a test notification"), icon: "bell-ring" })
                return rows
            }
            SettingsAtramentSlot {
                Layout.fillWidth: true
                settingsView: root
                heading: qsTr("Reminders")
                note: AppController.isWasm
                      ? qsTr("In the browser, reminders appear only while Brulion is open in a tab or as an installed app.")
                      : AppController.isAndroid
                        ? qsTr("Reminders and alarms are scheduled in Android and ring even when Brulion is closed.")
                        : qsTr("Reminders appear as system notifications while Brulion runs (also in the tray).")
                rows: remindersHost.remindersRows()
                // (Its self-test: ctest tst_views_qml_atrament_reminder_settings.)
                selfTestScript: "reminder-settings-atrament-selftest"
                selfTestUrl: Qt.resolvedUrl("../dev/SettingsRemindersAtramentSelfTest.qml")
            }
        }
    }

    // Drawn by Atrament (settingsAtrament): the Application section's four groups, the clipper's
    // message and the remote control's status (QML) under their cards.
    Component {
        id: appAtramentSection
        ColumnLayout {
            spacing: Theme.space8
            SettingsAtramentSlot {
                Layout.fillWidth: true
                settingsView: root
                heading: qsTr("Performance")
                rows: root.performanceRows()
            }
            SettingsAtramentSlot {
                Layout.fillWidth: true
                settingsView: root
                heading: qsTr("Application")
                rows: root.applicationRows()
                // (Its self-test: ctest tst_views_qml_atrament_app_settings.)
                selfTestScript: "app-settings-atrament-selftest"
                selfTestUrl: Qt.resolvedUrl("../dev/SettingsAppAtramentSelfTest.qml")
            }
            // The Web Clipper browser extension (desktop: src/app/shell/webclippersetup.h,
            // docs/CLIPPER.md).
            ColumnLayout {
                visible: WebClipperSetup.available
                Layout.fillWidth: true
                spacing: Theme.space4
                SettingsAtramentSlot {
                    Layout.fillWidth: true
                    active: WebClipperSetup.available
                    settingsView: root
                    heading: qsTr("Browser extension (Web Clipper)")
                    note: qsTr("Save articles, selections, whole pages and screenshots from Chrome, Chromium, Brave, Edge and Firefox into this notebook, with their pictures. Install the extension in the browser, then connect the browsers here — once.")
                    rows: root.clipperRows(0)
                }
                BText {
                    objectName: "settingsWebClipperMessage"
                    Layout.fillWidth: true
                    visible: WebClipperSetup.message !== ""
                    color: WebClipperSetup.messageIsError ? Theme.dangerText : Theme.fgMuted
                    font.pixelSize: Theme.textSm
                    wrapMode: Text.Wrap
                    text: WebClipperSetup.message
                }
            }
            // AI agents and scripts driving the running app (docs/CLI.md "Remote control").
            ColumnLayout {
                visible: AppController.remoteControl.available === true
                Layout.fillWidth: true
                spacing: Theme.space4
                SettingsAtramentSlot {
                    Layout.fillWidth: true
                    active: AppController.remoteControl.available === true
                    settingsView: root
                    heading: qsTr("For developers")
                    rows: root.developerRows()
                }
                BText {
                    objectName: "settingsRemoteControlStatus"
                    Layout.fillWidth: true
                    visible: text !== ""
                    variant: "muted"
                    font.pixelSize: Theme.textSm
                    wrapMode: Text.Wrap
                    text: root.remoteControlStatus()
                }
            }
        }
    }

    Component {
        id: syncSection
        // The sync area's section (qml/io/SyncSettings.qml): status of both ways, the sync
        // center, the Nextcloud account form.
        SyncSettings {
            atrament: root.settingsAtrament
            settingsView: root
        }
    }

    Component {
        id: backupsSection
        // (Drawn by Atrament with the settings: the section hosts its own groups.)
        ShellBackupSettings {
            atrament: root.settingsAtrament
            settingsView: root
        }
    }

    Component {
        id: privacySection
        // (Drawn by Atrament with the settings: the section hosts its own groups.)
        ShellPrivacySettings {
            atrament: root.settingsAtrament
            settingsView: root
        }
    }

    Component {
        id: shortcutsSection
        // (Drawn by Atrament with the settings: its card of commands a group it hosts.)
        ShellShortcutSettings {
            atrament: root.settingsAtrament
            settingsView: root
        }
    }

    Component {
        id: searchSection
        ColumnLayout {
            spacing: Theme.space8
            AttachmentSettings {
                atrament: root.settingsAtrament
                settingsView: root
            }
            // Search by meaning (qml/shell/ShellSemanticSettings: the model on this device).
            ShellSemanticSettings {
                atrament: root.settingsAtrament
                settingsView: root
            }
        }
    }

    Component {
        id: automationSection
        // (Drawn by Atrament with the settings: its first card a group it hosts.)
        ShellAutomationSettings {
            atrament: root.settingsAtrament
            settingsView: root
        }
    }

    Component {
        id: appSection
        ColumnLayout {
            spacing: Theme.space8

            SettingsGroup {
                heading: qsTr("Performance")

                SettingSwitch {
                    objectName: "settingsSaveMemory"
                    text: qsTr("Save memory")
                    description: AppSettings.saveMemory
                                 ? qsTr("Views, menus and dialogs not in use are let go of and made again when needed, and a while after you leave Brulion it gives back what it holds. For devices with little memory.")
                                 : qsTr("Every view is built ahead and kept, also while Brulion is in the background, so switching is instant. Brulion lets go only when the system runs low on memory.")
                    iconName: "gauge"
                    checked: AppSettings.saveMemory
                    onToggled: AppSettings.saveMemory = checked
                }
            }

            SettingsGroup {
                heading: qsTr("Application")

                SettingSwitch {
                    visible: AppController.isDesktop
                    enabled: AppController.trayAvailable
                    text: qsTr("Keep running in the system tray")
                    description: AppController.trayAvailable
                                 ? qsTr("Closing the window keeps Brulion in the tray, so reminders still ring.")
                                 : qsTr("No system tray was found on this desktop.")
                    iconName: "monitor"
                    checked: AppSettings.closeToTray
                    onToggled: AppSettings.closeToTray = checked
                }
                // What a single click on the tray icon does (DesktopTray): the window, or the
                // tray calendar (ShellTrayCalendar; the default).
                ShellSettingRow {
                    objectName: "settingsTrayClick"
                    visible: AppController.isDesktop
                    enabled: AppController.trayAvailable
                    title: qsTr("Click on the tray icon")
                    description: qsTr("A double click always shows the window. The calendar shows the month with its tasks and reminders; it is also in the icon's menu.")
                    BSegmented {
                        accessibleName: qsTr("Click on the tray icon")
                        model: [
                            { value: "window", text: qsTr("Window"), icon: "monitor" },
                            { value: "calendar", text: qsTr("Calendar"), icon: "calendar" }
                        ]
                        currentValue: AppSettings.trayClick
                        onActivated: (value) => AppSettings.trayClick = value
                    }
                }
                // Windows: the Run key (src/platform/autostart.h); with a separate
                // BRULION_PROFILE shown, but disabled.
                SettingSwitch {
                    objectName: "settingsStartAtLogin"
                    visible: AppController.autostartAvailability !== "unsupported"
                    enabled: AppController.autostartAvailability === "available"
                    text: qsTr("Start when you sign in")
                    description: AppController.autostartAvailability === "profile"
                                 ? qsTr("Not in a separate profile (BRULION_PROFILE): Windows starts the default one.")
                                 : AppController.trayAvailable
                                   ? qsTr("Brulion starts hidden in the tray, so reminders ring from the moment you sign in.")
                                   : qsTr("Brulion starts after you sign in.")
                    iconName: "power"
                    Binding on checked { value: AppController.startAtLogin }
                    onToggled: {
                        AppController.startAtLogin = checked
                        // Refused: show the real state again.
                        checked = AppController.startAtLogin
                    }
                }
                ShellSettingRow {
                    title: qsTr("Event log")
                    description: qsTr("What the app and the sync did, step by step. It stays on this device; share it when something does not work.")
                    BBadge {
                        visible: Logs.problemCount > 0
                        count: Logs.problemCount
                        variant: "warning"
                        Accessible.name: qsTr("%n warning(s) or error(s)", "", Logs.problemCount)
                    }
                    BButton {
                        objectName: "settingsOpenLog"
                        text: qsTr("Open")
                        iconName: "scroll-text"
                        size: "small"
                        onClicked: AppController.navigate({ view: "logs" })
                    }
                }
                SettingSwitch {
                    objectName: "settingsDetailedLog"
                    text: qsTr("Detailed log")
                    description: qsTr("Also writes every request to the server (never note contents or passwords). Turn it on when syncing gives trouble.")
                    iconName: "scroll-text"
                    checked: Logs.detailed
                    onToggled: Logs.detailed = checked
                }
                SettingSwitch {
                    objectName: "settingsCheckUpdates"
                    visible: AppController.updates.supported
                    text: qsTr("Check for new versions")
                    description: qsTr("Once a day Brulion asks GitHub for a newer version. Nothing about your notes is sent.")
                    iconName: "download"
                    checked: AppController.updates.enabled
                    onToggled: AppController.updates.enabled = checked
                }
                ShellSettingRow {
                    title: qsTr("Version")
                    description: qsTr("Brulion %1 · %2").arg(AppController.version).arg(AppController.platform)
                    BButton {
                        text: qsTr("About")
                        iconName: "info"
                        size: "small"
                        variant: "ghost"
                        onClicked: AppController.requestUiAction("about")
                    }
                }
                ShellSettingRow {
                    title: qsTr("Licence")
                    description: qsTr("Free software: GNU Affero General Public License 3.0 or later (AGPL-3.0). Icons: Lucide (ISC). Fonts: Inter, Literata, JetBrains Mono; emoji and symbols: Noto Emoji, Noto Sans Math (OFL 1.1).")
                    BButton {
                        text: qsTr("Read")
                        iconName: "external-link"
                        size: "small"
                        variant: "ghost"
                        onClicked: Workspace.openUrl("https://www.gnu.org/licenses/agpl-3.0.html")
                    }
                }
                ShellSettingRow {
                    title: qsTr("Source code")
                    description: "github.com/janusz-bit/brulion"
                    BButton {
                        text: qsTr("Open")
                        iconName: "external-link"
                        size: "small"
                        variant: "ghost"
                        onClicked: Workspace.openUrl("https://github.com/janusz-bit/brulion")
                    }
                }
            }

            // The Web Clipper browser extension (desktop: src/app/shell/webclippersetup.h,
            // docs/CLIPPER.md): which browsers reach Brulion's native messaging host; connecting
            // them writes the host manifests as `brulion-cli clip install` does.
            SettingsGroup {
                objectName: "settingsWebClipper"
                visible: WebClipperSetup.available
                heading: qsTr("Browser extension (Web Clipper)")

                BText {
                    Layout.fillWidth: true
                    variant: "muted"
                    font.pixelSize: Theme.textSm
                    wrapMode: Text.Wrap
                    text: qsTr("Save articles, selections, whole pages and screenshots from Chrome, Chromium, Brave, Edge and Firefox into this notebook, with their pictures. Install the extension in the browser, then connect the browsers here — once.")
                }
                // One block of rows: the card's hairlines go around it (the list is built anew on
                // every refresh, which the dividers between the card's own rows would not follow).
                ColumnLayout {
                    objectName: "settingsWebClipperBrowsers"
                    Layout.fillWidth: true
                    spacing: Theme.space4
                    Repeater {
                        model: WebClipperSetup.browsers
                        delegate: ShellSettingRow {
                            id: browserRow
                            required property string browserId
                            required property string browserName
                            required property string statusText
                            required property bool connected
                            required property bool broken
                            objectName: "settingsWebClipper_" + browserRow.browserId
                            Layout.fillWidth: true
                            title: browserRow.browserName
                            description: browserRow.statusText
                            BBadge {
                                visible: browserRow.connected || browserRow.broken
                                text: browserRow.broken ? qsTr("Broken") : qsTr("Connected")
                                variant: browserRow.broken ? "warning" : "success"
                            }
                        }
                    }
                }
                // A Flow: on a phone's width the buttons wrap instead of leaving the card.
                Flow {
                    Layout.fillWidth: true
                    spacing: Theme.space2
                    BButton {
                        objectName: "settingsWebClipperConnect"
                        text: WebClipperSetup.connectedCount > 0 ? qsTr("Connect again") : qsTr("Connect browsers")
                        iconName: "link"
                        size: "small"
                        variant: WebClipperSetup.connectedCount > 0 ? "secondary" : "primary"
                        onClicked: WebClipperSetup.connectBrowsers()
                    }
                    BButton {
                        objectName: "settingsWebClipperDisconnect"
                        visible: WebClipperSetup.connectedCount > 0
                        text: qsTr("Disconnect")
                        size: "small"
                        variant: "ghost"
                        onClicked: WebClipperSetup.disconnectBrowsers()
                    }
                    BButton {
                        text: qsTr("How to install the extension")
                        iconName: "external-link"
                        size: "small"
                        variant: "ghost"
                        onClicked: Workspace.openUrl("https://github.com/janusz-bit/brulion/blob/main/docs/CLIPPER.md")
                    }
                }
                BText {
                    objectName: "settingsWebClipperMessage"
                    Layout.fillWidth: true
                    visible: WebClipperSetup.message !== ""
                    color: WebClipperSetup.messageIsError ? Theme.dangerText : Theme.fgMuted
                    font.pixelSize: Theme.textSm
                    wrapMode: Text.Wrap
                    text: WebClipperSetup.message
                }
            }

            // AI agents and scripts driving the running app (desktop: src/app/shell/remotecontrol.h,
            // docs/CLI.md "Remote control"). The setting is this device's; --remote-control turns it
            // on for one run.
            SettingsGroup {
                objectName: "settingsDeveloper"
                visible: AppController.remoteControl.available === true
                heading: qsTr("For developers")

                SettingSwitch {
                    objectName: "settingsRemoteControl"
                    text: qsTr("Allow agents to control the app (local socket)")
                    description: qsTr("AI agents and scripts can then see and use Brulion (brulion-cli app). Any program you run could read your notes too: turn it on only while you need it.")
                    iconName: "terminal"
                    checked: AppController.remoteControl.setting === true
                    onToggled: AppSettings.setValue("devtools/remoteControl", checked)
                }
                BText {
                    objectName: "settingsRemoteControlStatus"
                    Layout.fillWidth: true
                    visible: text !== ""
                    variant: "muted"
                    font.pixelSize: Theme.textSm
                    wrapMode: Text.Wrap
                    text: {
                        const rc = AppController.remoteControl
                        if (rc.error)
                            return qsTr("The socket could not be opened: %1").arg(rc.error)
                        if (!rc.active)
                            return ""
                        return (rc.forced ? qsTr("On for this run (started with --remote-control).") + " " : "")
                                + qsTr("Listening at %1").arg(rc.socket)
                    }
                }
            }
        }
    }
}
