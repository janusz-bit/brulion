pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Brulion

// IntroView — the intro on the first start (AppController.introPending), before the notebook is
// chosen (OnboardingView). Four steps, each changes its settings at once and every one of them
// stays in Settings:
//   1. Language — English (the default) or Polski; the whole UI switches at once.
//   2. Look — the theme (Black — the default —, Dark blue-grey, Light, System) as previews in
//      their own colours, the accent colour, the text size, reduce motion.
//   3. Permissions — what reminders need on this platform: Android's notifications, exact alarms,
//      alarms over the lock screen and "All files access" (only for a folder on the phone's
//      storage); the browser's notifications; on the desktop the tray and start at sign-in. The
//      reminders switch and a test notification on every platform.
//   4. Notes — the first notebook's settings (journal and page mode, journal file names, first
//      day of the week, default reminder time): AppSettings.newNotebookConfig, written to the
//      next new notebook (AppController::applyIntroNotebookConfig).
// "Skip" ends the intro with the defaults (the start screen, OnboardingView, follows); the last
// step ends it too: on the desktop its "Start writing" opens the suggested notebook folder — the
// last notebook's, else AppController.defaultVaultPath, named on the step with "Choose another…"
// for the start screen — straight into today's journal, the caret ready (one welcome, then the
// work: the judges of round 2 read the start screen after the intro as a second "Welcome",
// docs/REDESIGN.md "First start"); elsewhere (Android's folders and permissions, the browser)
// "Choose a notebook" leads to the start screen (AppController.finishIntro()). Back: the button, Android's back gesture (Main.qml calls
// backStep()), Alt+Left; Continue: the button, Ctrl+Enter.
Rectangle {
    id: root

    property var route: ({})

    readonly property real safeTop: SafeArea.margins.top
    readonly property real safeBottom: SafeArea.margins.bottom
    property int step: 0
    readonly property list<var> steps: [
        { id: "language", title: qsTr("Language"), icon: "languages" },
        { id: "look", title: qsTr("Look"), icon: "palette" },
        { id: "permissions", title: qsTr("Permissions"), icon: "shield-check" },
        { id: "notes", title: qsTr("Notes"), icon: "notebook-pen" }
    ]
    readonly property bool lastStep: step === steps.length - 1

    color: Theme.bg
    focus: true

    /// One step back; false on the first one (Android's back gesture then leaves the app).
    function backStep(): bool {
        if (step === 0)
            return false
        --step
        return true
    }
    function nextStep(): void {
        if (lastStep && startsHere)
            startWriting()
        else if (lastStep)
            finish()
        else
            ++step
    }
    function finish(): void {
        AppController.finishIntro()
    }
    /// The last step's primary action opens the notebook at once (the desktop: a folder of its own).
    readonly property bool startsHere: AppController.isDesktop
    /// The folder "Start writing" opens.
    readonly property string startFolder: AppSettings.currentVault !== "" ? AppSettings.currentVault
                                                                           : AppController.defaultVaultPath
    /// "Start writing": the notebook opened (made when new, with step 4's settings), today's
    /// journal with the caret ready (AppController.openToday() waits for the notebook), the intro
    /// done.
    function startWriting(): void {
        AppController.openVault(root.startFolder)
        AppController.openToday()
        AppController.finishIntro()
    }

    onStepChanged: flick.contentY = 0
    Keys.onPressed: (event) => {
        if (event.key === Qt.Key_Back && root.backStep()) {
            event.accepted = true
        } else if (event.key === Qt.Key_Left && (event.modifiers & Qt.AltModifier) && root.backStep()) {
            event.accepted = true
        } else if ((event.key === Qt.Key_Return || event.key === Qt.Key_Enter)
                   && (event.modifiers & Qt.ControlModifier)) {
            root.nextStep()
            event.accepted = true
        }
    }

    // ---- The first notebook's settings (step 4) ----------------------------------------------
    readonly property var notebookDefaults: ({
        journalMode: "outline",
        pageMode: "document",
        journalFileFormat: "yyyy-MM-dd",
        weekStartsOn: 1,
        defaultReminderTime: "09:00"
    })
    /// The first notebook's setting `key` as chosen, else its default (texts; notebookInt: numbers).
    function notebookText(key: string): string {
        return Js.hasKey(AppSettings.newNotebookConfig, key) ? AppController.routeText(AppSettings.newNotebookConfig, key)
                                                             : AppController.routeText(root.notebookDefaults, key)
    }
    function notebookInt(key: string): int {
        return Js.hasKey(AppSettings.newNotebookConfig, key) ? AppController.routeInt(AppSettings.newNotebookConfig, key, 0)
                                                             : AppController.routeInt(root.notebookDefaults, key, 0)
    }
    MapHolder { id: notebookChange }
    function setNotebookValue(key: string, value: var): void {
        notebookChange.map = Js.withKey({}, key, value)
        AppSettings.newNotebookConfig = Js.merged(Js.merged(root.notebookDefaults, AppSettings.newNotebookConfig), notebookChange.map)
    }
    /// Today's date written in `format` (the journal file name formats).
    function todayAs(format: string): string {
        return Qt.formatDate(AppController.today(0), format)
    }
    function journalFormats(): list<var> {
        return [{ value: "yyyy-MM-dd", text: root.todayAs("yyyy-MM-dd") },
                { value: "dd.MM.yyyy", text: root.todayAs("dd.MM.yyyy") },
                { value: "yyyy_MM_dd", text: root.todayAs("yyyy_MM_dd") }]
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
    /// The accent colours ({ value, name }).
    readonly property list<var> accents: [
        { value: "coral", name: qsTr("Coral") },
        { value: "red", name: qsTr("Red") },
        { value: "blue", name: qsTr("Blue") },
        { value: "green", name: qsTr("Green") },
        { value: "teal", name: qsTr("Teal") },
        { value: "violet", name: qsTr("Violet") },
        { value: "graphite", name: qsTr("Graphite") }
    ]

    // ---- Pieces ------------------------------------------------------------------------------

    /// A step's heading: an icon in a disc, the title and what the step is for.
    component StepHeader: ColumnLayout {
        id: header
        property string icon
        property string title
        property string text
        Layout.fillWidth: true
        spacing: Theme.space3

        Rectangle {
            implicitWidth: 48
            implicitHeight: 48
            radius: 24
            color: Theme.accentBg
            BIcon {
                anchors.centerIn: parent
                name: header.icon
                size: Theme.iconSizeLg
                color: Theme.accentText
            }
        }
        BText {
            Layout.fillWidth: true
            text: header.title
            variant: "display"
            font.pixelSize: Theme.compact ? Theme.text2xl : Theme.text3xl
            wrapMode: Text.Wrap
            Accessible.role: Accessible.Heading
        }
        BText {
            Layout.fillWidth: true
            visible: header.text !== ""
            text: header.text
            variant: "muted"
            font.pixelSize: Theme.textMd
            lineHeight: Theme.lineHeightPx(Theme.textMd, Theme.lineHeight)
            wrapMode: Text.Wrap
        }
    }

    /// Settings rows on a card, divided by hairlines (as on the settings page).
    component Group: BCard {
        default property alias rows: groupColumn.data
        Layout.fillWidth: true
        padding: Theme.compact ? Theme.space4 : Theme.space5
        contentWidth: groupColumn.implicitWidth
        contentHeight: groupColumn.implicitHeight
        ColumnLayout {
            id: groupColumn
            anchors.fill: parent
            spacing: Theme.compact ? Theme.space6 : Theme.space8
        }
        ShellSettingDividers { column: groupColumn }
    }

    /// One of several equal cards to click: the chosen one is accented.
    component PickCard: BCard {
        property string title
        property bool chosen: false
        Layout.fillWidth: true
        Layout.preferredWidth: 1
        clickable: true
        tone: chosen ? "accent" : "default"
        accessibleName: title
        Accessible.checkable: true
        Accessible.checked: chosen
    }

    /// A choice shown as a card: a check when it is the chosen one.
    component ChoiceCard: PickCard {
        id: choice
        property string subtitle
        property string icon
        padding: Theme.space4

        RowLayout {
            anchors.fill: parent
            spacing: Theme.space3
            BIcon {
                visible: choice.icon !== ""
                name: choice.icon
                color: choice.chosen ? Theme.accentText : Theme.fgMuted
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2
                BText {
                    Layout.fillWidth: true
                    text: choice.title
                    variant: "label"
                    font.pixelSize: Theme.textMd
                    wrapMode: Text.Wrap
                }
                BText {
                    Layout.fillWidth: true
                    visible: choice.subtitle !== ""
                    text: choice.subtitle
                    variant: "muted"
                    font.pixelSize: Theme.textSm
                    wrapMode: Text.Wrap
                }
            }
            BIcon {
                name: choice.chosen ? "circle-check" : ""
                color: Theme.accentText
            }
        }
    }

    /// A theme as a small picture of the app in its own colours.
    component ThemeTile: PickCard {
        id: tile
        required property string mode       // "dark" | "light" | "system"
        property string surface: ""         // the dark or light background ("" for "system")
        readonly property var darkColors: ThemePalette.colors(true, AppSettings.lightSurface,
                                                             mode === "dark" ? surface : AppSettings.darkSurface,
                                                             Theme.accentName, Theme.customAccent, Theme.newLook)
        readonly property var lightColors: ThemePalette.colors(false, AppSettings.lightSurface, AppSettings.darkSurface,
                                                              Theme.accentName, Theme.customAccent, Theme.newLook)
        /// One "page" per half (two on "system").
        readonly property list<var> pages: mode === "system" ? [darkColors, lightColors] : [mode === "light" ? lightColors : darkColors]
        padding: Theme.space2

        ColumnLayout {
            anchors.fill: parent
            spacing: Theme.space2

            Item {
                Layout.fillWidth: true
                Layout.preferredHeight: 72
                clip: true

                Rectangle {
                    // "System": half light, half dark.
                    anchors.fill: parent
                    radius: Theme.radius
                    color: "" + AppController.routeText(tile.mode === "light" ? tile.lightColors : tile.darkColors, "bg")
                    border.width: 1
                    border.color: Theme.border
                }
                Rectangle {
                    visible: tile.mode === "system"
                    anchors { top: parent.top; bottom: parent.bottom; right: parent.right; margins: 1 }
                    width: parent.width / 2 - 1
                    radius: Theme.radius
                    color: "" + AppController.routeText(tile.lightColors, "bg")
                }
                Repeater {
                    // One "page" per half (two on "system").
                    model: tile.pages
                    // ThemePalette.colors(): { accent, fg, fgMuted, bgElevated, border, … }
                    delegate: Column {
                        id: page
                        required property color accent
                        required property color fg
                        required property color fgMuted
                        required property color bgElevated
                        required property color border
                        required property int index
                        readonly property real slot: tile.mode === "system" ? parent.width / 2 : parent.width
                        x: index * slot + Theme.space2
                        y: Theme.space2
                        width: slot - 2 * Theme.space2
                        spacing: 5
                        Rectangle { width: 10; height: 10; radius: 5; color: page.accent }
                        Rectangle { width: page.width * 0.8; height: 5; radius: 2; color: page.fg }
                        Rectangle { width: page.width * 0.6; height: 5; radius: 2; color: page.fgMuted }
                        Rectangle {
                            width: page.width
                            height: 16
                            radius: 4
                            color: page.bgElevated
                            border.width: 1
                            border.color: page.border
                        }
                    }
                }
            }
            RowLayout {
                Layout.fillWidth: true
                Layout.leftMargin: 2
                spacing: Theme.space1
                BText {
                    Layout.fillWidth: true
                    text: tile.title
                    variant: "label"
                    elide: Text.ElideRight
                }
                BIcon {
                    name: tile.chosen ? "circle-check" : ""
                    size: Theme.iconSizeSm
                    color: Theme.accentText
                }
            }
        }
    }

    /// A permission: what it is for, whether it is given, and the button that asks for it.
    component PermissionCard: BCard {
        id: permission
        required property string name
        property string title
        property string text
        property string icon
        property bool optional: false
        readonly property bool granted: AppController.routeFlag(AppController.permissions, name)
        objectName: "introPermission_" + name
        Layout.fillWidth: true
        padding: Theme.space4

        RowLayout {
            anchors.fill: parent
            spacing: Theme.space3
            BIcon {
                Layout.alignment: Qt.AlignTop
                Layout.topMargin: 2
                name: permission.icon
                color: permission.granted ? Theme.successText : Theme.fgMuted
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: Theme.space2
                RowLayout {
                    Layout.fillWidth: true
                    spacing: Theme.space2
                    BText {
                        Layout.fillWidth: true
                        text: permission.title
                        variant: "label"
                        wrapMode: Text.Wrap
                    }
                    BBadge {
                        text: permission.granted ? qsTr("Allowed")
                                                 : permission.optional ? qsTr("Optional") : qsTr("Not allowed")
                        variant: permission.granted ? "success" : permission.optional ? "neutral" : "warning"
                    }
                }
                BText {
                    Layout.fillWidth: true
                    text: permission.text
                    variant: "muted"
                    font.pixelSize: Theme.textSm
                    wrapMode: Text.Wrap
                }
                BButton {
                    visible: !permission.granted
                    objectName: "introAllow_" + permission.name
                    size: "small"
                    variant: permission.optional ? "secondary" : "primary"
                    text: qsTr("Allow")
                    iconName: "check"
                    onClicked: AppController.requestPermission(permission.name)
                }
            }
        }
    }

    // ---- Layout ------------------------------------------------------------------------------

    Flickable {
        id: flick
        anchors {
            top: parent.top
            topMargin: root.safeTop
            left: parent.left
            right: parent.right
            bottom: footer.top
        }
        contentWidth: width
        contentHeight: column.implicitHeight + 2 * margin
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        T.ScrollBar.vertical: BScrollBar {}

        readonly property int margin: Theme.compact ? Theme.space5 : Theme.space10

        ColumnLayout {
            id: column
            x: Math.round((flick.width - width) / 2)
            y: flick.margin
            width: Math.min(flick.width - 2 * flick.margin, 640)
            spacing: Theme.space6

            // ---- Progress: the steps as dots, "Skip" --------------------------------------
            RowLayout {
                Layout.fillWidth: true
                spacing: Theme.space2

                Image {
                    source: "qrc:/images/logo.svg"
                    sourceSize: Qt.size(28, 28)
                    Layout.preferredWidth: 28
                    Layout.preferredHeight: 28
                    Accessible.ignored: true
                }
                Row {
                    Layout.leftMargin: Theme.space2
                    spacing: 6
                    Repeater {
                        model: root.steps.length
                        delegate: Rectangle {
                            required property int index
                            width: index === root.step ? 22 : 8
                            height: 8
                            radius: 4
                            color: index <= root.step ? Theme.accent : Theme.borderStrong
                            Behavior on width { NumberAnimation { duration: Theme.durationFast } }
                        }
                    }
                }
                BText {
                    Layout.fillWidth: true
                    Layout.leftMargin: Theme.space2
                    objectName: "introProgress"
                    text: qsTr("Step %1 of %2").arg(root.step + 1).arg(root.steps.length)
                    variant: "muted"
                    font.pixelSize: Theme.textSm
                    elide: Text.ElideRight
                }
                BButton {
                    objectName: "introSkip"
                    visible: !root.lastStep
                    variant: "ghost"
                    size: "small"
                    text: qsTr("Skip")
                    onClicked: root.finish()
                }
            }

            StackLayout {
                Layout.fillWidth: true
                currentIndex: root.step
                // Only the shown step's height (StackLayout takes the tallest by default).
                Layout.preferredHeight: children[currentIndex] ? children[currentIndex].implicitHeight : 0

                // ---- 1. Language ---------------------------------------------------------
                ColumnLayout {
                    objectName: "introStep_language"
                    spacing: Theme.space6

                    StepHeader {
                        icon: "languages"
                        title: qsTr("Welcome to Brulion")
                        text: qsTr("Let's set Brulion up in a minute: language, look, permissions and your notes. Everything can be changed later in Settings.")
                    }
                    BText {
                        Layout.fillWidth: true
                        text: qsTr("Choose your language")
                        variant: "title"
                        Accessible.role: Accessible.Heading
                    }
                    GridLayout {
                        Layout.fillWidth: true
                        columns: Theme.compact ? 1 : 2
                        columnSpacing: Theme.space3
                        rowSpacing: Theme.space3
                        // The names in their own language: whoever does not read the current one
                        // still finds theirs.
                        ChoiceCard {
                            objectName: "introLanguage_en"
                            title: "English"
                            // (In English the name says it already.)
                            subtitle: qsTr("English") !== "English" ? qsTr("English") : ""
                            chosen: AppSettings.language === "en"
                            onClicked: AppSettings.language = "en"
                        }
                        ChoiceCard {
                            objectName: "introLanguage_pl"
                            title: "Polski"
                            subtitle: qsTr("Polish")
                            chosen: AppSettings.language === "pl"
                            onClicked: AppSettings.language = "pl"
                        }
                        ChoiceCard {
                            objectName: "introLanguage_de"
                            title: "Deutsch"
                            subtitle: qsTr("German")
                            chosen: AppSettings.language === "de"
                            onClicked: AppSettings.language = "de"
                        }
                    }
                    BText {
                        Layout.fillWidth: true
                        text: qsTr("You can type dates in your language or in English: “morgen 9:00”, “jutro 9:00”, “tomorrow 9:00”.")
                        variant: "faint"
                        font.pixelSize: Theme.textSm
                        wrapMode: Text.Wrap
                    }
                }

                // ---- 2. Look -------------------------------------------------------------
                ColumnLayout {
                    objectName: "introStep_look"
                    spacing: Theme.space6

                    StepHeader {
                        icon: "palette"
                        title: qsTr("Choose your look")
                        text: qsTr("Graphite is soft on the eyes; black saves power on OLED screens.")
                    }
                    GridLayout {
                        Layout.fillWidth: true
                        columns: Theme.compact ? 2 : 4
                        columnSpacing: Theme.space3
                        rowSpacing: Theme.space3

                        ThemeTile {
                            objectName: "introTheme_graphite"
                            mode: "dark"
                            surface: "graphite"
                            title: qsTr("Graphite", "theme")
                            chosen: AppSettings.themeMode === "dark" && AppSettings.darkSurface === "graphite"
                            onClicked: { AppSettings.themeMode = "dark"; AppSettings.darkSurface = "graphite" }
                        }
                        ThemeTile {
                            objectName: "introTheme_black"
                            mode: "dark"
                            surface: "black"
                            title: qsTr("Black")
                            chosen: AppSettings.themeMode === "dark" && AppSettings.darkSurface === "black"
                            onClicked: { AppSettings.themeMode = "dark"; AppSettings.darkSurface = "black" }
                        }
                        ThemeTile {
                            objectName: "introTheme_light"
                            mode: "light"
                            title: qsTr("Light")
                            chosen: AppSettings.themeMode === "light"
                            onClicked: AppSettings.themeMode = "light"
                        }
                        ThemeTile {
                            objectName: "introTheme_system"
                            mode: "system"
                            title: qsTr("System")
                            chosen: AppSettings.themeMode === "system"
                            onClicked: AppSettings.themeMode = "system"
                        }
                    }
                    Group {
                        ShellSettingRow {
                            id: accentRow
                            title: qsTr("Accent colour")
                            description: qsTr("Marks today, the current tab and highlights.")
                            Flow {
                                // The presets on one line, else even lines (filling up to that).
                                Layout.fillWidth: true
                                Layout.maximumWidth: accentRow.evenWrapWidth(root.accents.length, Theme.touchUi ? Theme.touchTarget : 34)
                                spacing: 0
                                Repeater {
                                    model: root.accents
                                    delegate: BColorSwatch {
                                        id: swatch
                                        required property string value
                                        required property string name
                                        objectName: "introAccent_" + value
                                        color: "" + ThemePalette.accentSwatch(value, "", Theme.dark,
                                                                              Theme.dark ? Theme.darkSurface : Theme.lightSurface,
                                                                              Theme.newLook)
                                        label: name
                                        selected: Theme.accentName === value
                                        onClicked: AppSettings.accentColor = swatch.value
                                    }
                                }
                            }
                        }
                        ShellSettingRow {
                            title: qsTr("Text size")
                            BSegmented {
                                objectName: "introFontScale"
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
                        BSwitch {
                            Layout.fillWidth: true
                            text: qsTr("Reduce motion")
                            description: qsTr("Turn off animations.")
                            checked: AppSettings.reducedMotion
                            onToggled: AppSettings.reducedMotion = checked
                        }
                    }
                }

                // ---- 3. Permissions --------------------------------------------------------
                ColumnLayout {
                    objectName: "introStep_permissions"
                    spacing: Theme.space4

                    StepHeader {
                        Layout.bottomMargin: Theme.space2
                        icon: "shield-check"
                        title: qsTr("Permissions")
                        text: AppController.isAndroid
                              ? qsTr("Reminders and alarms ring on time even when Brulion is closed — Android asks you to allow that. Each button opens the system's question or its settings; come back here afterwards.")
                              : AppController.isWasm
                                ? qsTr("The browser shows reminders as notifications once you allow them. They appear while Brulion is open in a tab or installed as an app.")
                                : qsTr("Nothing to allow on this computer: reminders appear as system notifications while Brulion runs. Keep it running in the tray so they ring with the window closed.")
                    }

                    // Android
                    PermissionCard {
                        visible: AppController.isAndroid
                        name: "notifications"
                        icon: "bell"
                        title: qsTr("Notifications")
                        text: qsTr("Shows your reminders, alarms and the quick note.")
                    }
                    PermissionCard {
                        visible: AppController.permissions.exactAlarmsNeeded === true
                        name: "exactAlarms"
                        icon: "alarm-clock"
                        title: qsTr("Exact alarms")
                        text: qsTr("Reminders ring on the minute instead of a few minutes late.")
                    }
                    PermissionCard {
                        visible: AppController.permissions.fullScreenNeeded === true
                        name: "fullScreenAlarms"
                        icon: "bell-ring"
                        title: qsTr("Alarms over the lock screen")
                        text: qsTr("An alarm shows its full screen like a clock app, so you can stop or snooze it at once.")
                    }
                    PermissionCard {
                        visible: AppController.permissions.storagePermissionNeeded === true
                        name: "allFilesAccess"
                        icon: "folder"
                        optional: true
                        title: qsTr("All files access")
                        text: qsTr("Only for notes in a folder on the phone's storage — for example one shared with Syncthing. Notes in the app's own storage do not need it; Brulion asks again when you choose such a folder.")
                    }
                    // The browser
                    PermissionCard {
                        visible: AppController.isWasm && AppController.permissions.notificationsSupported === true
                        name: "notifications"
                        icon: "bell"
                        title: qsTr("Notifications")
                        text: qsTr("The browser asks once. Without it, reminders show only inside the app.")
                    }
                    BCard {
                        Layout.fillWidth: true
                        visible: AppController.isWasm && AppController.permissions.notificationsSupported !== true
                        tone: "warning"
                        padding: Theme.space3
                        BText {
                            width: parent.width
                            text: qsTr("This browser cannot show notifications: reminders show only inside the app.")
                            wrapMode: Text.Wrap
                        }
                    }

                    Group {
                        BSwitch {
                            objectName: "introReminders"
                            Layout.fillWidth: true
                            text: qsTr("Reminders and alarms")
                            description: qsTr("Notify me about ⏰ reminders and ring ⏰! alarms.")
                            iconName: "bell"
                            checked: AppSettings.remindersEnabled
                            onToggled: AppSettings.remindersEnabled = checked
                        }
                        // The desktop: what keeps reminders ringing with the window closed.
                        BSwitch {
                            Layout.fillWidth: true
                            visible: AppController.isDesktop && AppController.trayAvailable
                            text: qsTr("Keep running in the system tray")
                            description: qsTr("Closing the window keeps Brulion in the tray, so reminders still ring.")
                            iconName: "monitor"
                            checked: AppSettings.closeToTray
                            onToggled: AppSettings.closeToTray = checked
                        }
                        BSwitch {
                            Layout.fillWidth: true
                            visible: AppController.autostartAvailability === "available"
                            text: qsTr("Start when you sign in")
                            description: qsTr("Brulion starts hidden in the tray, so reminders ring from the moment you sign in.")
                            iconName: "power"
                            Binding on checked { value: AppController.startAtLogin }
                            onToggled: {
                                AppController.startAtLogin = checked
                                // (Refused: the switch shows how it is.)
                                checked = AppController.startAtLogin
                            }
                        }
                        ShellSettingRow {
                            title: qsTr("Try it")
                            description: qsTr("Send a test notification to see how reminders look.")
                            BButton {
                                objectName: "introTestNotification"
                                size: "small"
                                text: qsTr("Test notification")
                                iconName: "bell-ring"
                                enabled: AppSettings.remindersEnabled
                                onClicked: AppController.sendTestNotification()
                            }
                        }
                    }
                }

                // ---- 4. Notes ---------------------------------------------------------------
                ColumnLayout {
                    objectName: "introStep_notes"
                    spacing: Theme.space6

                    StepHeader {
                        icon: "notebook-pen"
                        title: qsTr("How do you like your notes?")
                        text: qsTr("For your new notebook — a notebook you already use keeps its own settings. Change them any time in Settings → Notebook.")
                    }
                    BText {
                        Layout.fillWidth: true
                        text: qsTr("Daily journal")
                        variant: "title"
                        Accessible.role: Accessible.Heading
                    }
                    GridLayout {
                        Layout.fillWidth: true
                        columns: Theme.compact ? 1 : 2
                        columnSpacing: Theme.space3
                        rowSpacing: Theme.space3
                        ChoiceCard {
                            objectName: "introJournal_outline"
                            icon: "list"
                            title: qsTr("Outline")
                            subtitle: qsTr("Every line is a bullet you can fold, move and link to — like Logseq.")
                            chosen: root.notebookText("journalMode") === "outline"
                            onClicked: root.setNotebookValue("journalMode", "outline")
                        }
                        ChoiceCard {
                            objectName: "introJournal_document"
                            icon: "file-text"
                            title: qsTr("Document")
                            subtitle: qsTr("Paragraphs, headings and lists, edited in place — like Obsidian.")
                            chosen: root.notebookText("journalMode") === "document"
                            onClicked: root.setNotebookValue("journalMode", "document")
                        }
                    }
                    Group {
                        ShellSettingRow {
                            title: qsTr("New pages")
                            description: qsTr("The mode a new page starts in; each page can switch later.")
                            BSegmented {
                                objectName: "introPageMode"
                                accessibleName: qsTr("New pages")
                                model: [
                                    { value: "document", text: qsTr("Document"), icon: "file-text" },
                                    { value: "outline", text: qsTr("Outline"), icon: "list" }
                                ]
                                currentValue: root.notebookText("pageMode")
                                onActivated: (value) => root.setNotebookValue("pageMode", value)
                            }
                        }
                        ShellSettingRow {
                            title: qsTr("Journal file names")
                            description: qsTr("How today's page is named in the folder.")
                            BSegmented {
                                objectName: "introJournalFormat"
                                accessibleName: qsTr("Journal file names")
                                model: root.journalFormats()
                                currentValue: root.notebookText("journalFileFormat")
                                onActivated: (value) => root.setNotebookValue("journalFileFormat", value)
                            }
                        }
                        ShellSettingRow {
                            title: qsTr("First day of the week")
                            BSegmented {
                                objectName: "introWeekStart"
                                accessibleName: qsTr("First day of the week")
                                model: [
                                    { value: 1, text: qsTr("Monday") },
                                    { value: 7, text: qsTr("Sunday") },
                                    { value: 6, text: qsTr("Saturday") }
                                ]
                                currentValue: root.notebookInt("weekStartsOn")
                                onActivated: (value) => root.setNotebookValue("weekStartsOn", value)
                            }
                        }
                        ShellSettingRow {
                            title: qsTr("Default reminder time")
                            description: qsTr("For reminders written without a time.")
                            BButton {
                                objectName: "introReminderTime"
                                size: "small"
                                text: root.notebookText("defaultReminderTime")
                                iconName: "clock"
                                onClicked: reminderTimeDialog.openFor(root.notebookText("defaultReminderTime"))
                            }
                        }
                    }
                    // Where "Start writing" puts the notes, and the way to another folder (the
                    // start screen: an Obsidian vault, a synced folder, an import, the sample).
                    Group {
                        visible: root.startsHere
                        ShellSettingRow {
                            objectName: "introNotebookFolder"
                            title: qsTr("Your notebook folder")
                            description: root.startFolder
                            BButton {
                                objectName: "introChooseNotebook"
                                size: "small"
                                variant: "ghost"
                                text: qsTr("Choose another…")
                                iconName: "folder-open"
                                onClicked: root.finish()
                            }
                        }
                    }
                }
            }
        }
    }

    // ---- Footer: Back, Continue ------------------------------------------------------------
    Rectangle {
        id: footer
        anchors {
            left: parent.left
            right: parent.right
            bottom: parent.bottom
            bottomMargin: Math.max(root.safeBottom, KeyboardInsets.overlap)
        }
        implicitHeight: footerRow.implicitHeight + 2 * Theme.space3
        color: Theme.bg

        Rectangle {
            anchors.top: parent.top
            width: parent.width
            height: 1
            color: Theme.borderSubtle
        }
        RowLayout {
            id: footerRow
            anchors.verticalCenter: parent.verticalCenter
            x: Math.round((parent.width - width) / 2)
            width: Math.min(parent.width - 2 * flick.margin, 640)
            spacing: Theme.space2

            BButton {
                objectName: "introBack"
                visible: root.step > 0
                variant: "ghost"
                text: qsTr("Back")
                iconName: "arrow-left"
                onClicked: root.backStep()
            }
            Item { Layout.fillWidth: true }
            BButton {
                objectName: "introContinue"
                variant: "primary"
                text: root.lastStep ? (root.startsHere ? qsTr("Start writing") : qsTr("Choose a notebook")) : qsTr("Continue")
                iconName: "arrow-right"
                iconRight: true
                onClicked: root.nextStep()
            }
        }
    }

    BTimePickerDialog {
        id: reminderTimeDialog
        objectName: "introReminderTimeDialog"
        onPicked: (value) => root.setNotebookValue("defaultReminderTime", value)
    }
}
