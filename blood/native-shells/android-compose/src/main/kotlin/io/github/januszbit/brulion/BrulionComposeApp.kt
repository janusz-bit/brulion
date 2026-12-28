package io.github.januszbit.brulion

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.AutoAwesome
import androidx.compose.material.icons.filled.Book
import androidx.compose.material.icons.filled.CheckBox
import androidx.compose.material.icons.filled.Description
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.dp

private val PhonePrimaryDestinations = listOf(
    BrulionDestination.Journal,
    BrulionDestination.Tasks,
    BrulionDestination.Search,
    BrulionDestination.Agents,
    BrulionDestination.Settings,
)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BrulionComposeApp() {
    var darkTheme by remember { mutableStateOf(true) }
    var locale by remember { mutableStateOf("en") }
    var destination by remember { mutableStateOf(BrulionDestination.Journal) }
    var activeAuxiliary by remember { mutableStateOf<BrulionAuxiliaryView?>(null) }
    var activeSettingsSection by remember { mutableStateOf(BrulionSettingsSection.Appearance) }
    var activePageId by remember { mutableStateOf("Welcome.md") }
    var editorText by remember {
        mutableStateOf("# Brulion Android\n\n- [ ] Test Nocny 2 on Compose\n- [ ] Verify Rust-TCB E2EE delegation\n- Łódź ąćęłńóśźż\n")
    }
    var searchQuery by remember { mutableStateOf("") }
    var searchResultsJson by remember { mutableStateOf("[]") }
    var treeJson by remember { mutableStateOf("{}") }
    var eventsJson by remember { mutableStateOf("[]") }
    var uiStateJson by remember { mutableStateOf("{}") }
    var hostStatusJson by remember { mutableStateOf("") }
    var persistenceRev by remember { mutableLongStateOf(0L) }
    var cryptoTcbVerified by remember { mutableStateOf(false) }
    val strokes = remember { mutableStateListOf<List<Offset>>() }

    val sessionHandle = remember {
        val h = BrulionJniBridge.openMemory(BrulionJniBridge.PLATFORM_ANDROID)
        BrulionJniBridge.rpc(h, "vault.create", "{\"path\":\"/notatki-android\"}")
        val escaped = escapeJson(editorText)
        BrulionJniBridge.rpc(h, "page.create", "{\"path\":\"$activePageId\",\"content\":\"$escaped\"}")
        cryptoTcbVerified = BrulionJniBridge.verifyRustCryptoTcb(h)
        treeJson = BrulionJniBridge.rpc(h, "tree.list", "{}").json
        eventsJson = BrulionJniBridge.pollEvents(h)
        uiStateJson = BrulionJniBridge.uiState(h)
        persistenceRev = BrulionJniBridge.persistenceRev(h)
        h
    }

    DisposableEffect(sessionHandle) {
        onDispose {
            BrulionJniBridge.close(sessionHandle)
        }
    }

    fun saveCurrentNote() {
        val escaped = escapeJson(editorText)
        BrulionJniBridge.rpc(
            sessionHandle,
            "page.write",
            "{\"pageId\":\"$activePageId\",\"content\":\"$escaped\"}",
        )
        eventsJson = BrulionJniBridge.pollEvents(sessionHandle)
        persistenceRev = BrulionJniBridge.persistenceRev(sessionHandle)
    }

    fun runSearch() {
        val escaped = escapeJson(searchQuery)
        searchResultsJson = BrulionJniBridge.rpc(
            sessionHandle,
            "search.query",
            "{\"query\":\"$escaped\"}",
        ).json
    }

    fun runHostCheck(command: String, paramsJson: String = "{}") {
        val rep = BrulionJniBridge.hostCall(sessionHandle, command, paramsJson)
        hostStatusJson = when {
            rep.isOk -> "OK ($command): ${rep.json.take(180)}"
            rep.json.contains("host_tls_required") || rep.json.contains("\"route\":\"HostTlsRequired\"") ->
                "Fail-closed ($command): host_tls_required"
            rep.json.contains("host_runtime_required") || rep.json.contains("\"route\":\"HostRuntimeRequired\"") ->
                "Fail-closed ($command): host_runtime_required"
            rep.isDelegatedToRustFfi -> "Fail-closed ($command): delegate_rust_ffi"
            else -> "Error ($command): ${rep.json.take(180)}"
        }
    }

    fun selectDestination(next: BrulionDestination) {
        destination = next
        activeAuxiliary = null
        BrulionJniBridge.uiAction(sessionHandle, "{\"action\":\"navigate\",\"destination\":\"${next.key}\"}")
        uiStateJson = BrulionJniBridge.uiState(sessionHandle)
    }

    BrulionTheme(darkTheme = darkTheme) {
        BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
            val isPhone = maxWidth < BrulionTokens.PhoneMaxExclusive ||
                maxHeight < BrulionTokens.PhoneLandscapeHeightMaxExclusive

            val workspaceContent: @Composable (Modifier) -> Unit = { mod ->
                Column(
                    modifier = mod
                        .fillMaxSize()
                        .background(MaterialTheme.colorScheme.background)
                        .padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    // Fail-closed hybrid Rust-TCB E2EE status banner
                    Surface(
                        color = if (cryptoTcbVerified) {
                            BrulionTokens.Nocny2Success.copy(alpha = 0.14f)
                        } else {
                            BrulionTokens.Nocny2Warning.copy(alpha = 0.16f)
                        },
                        modifier = Modifier
                            .fillMaxWidth()
                            .defaultMinSize(minHeight = BrulionTokens.MinTouchTarget),
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Icon(Icons.Filled.Lock, contentDescription = "Crypto TCB")
                            Text(
                                text = if (cryptoTcbVerified) {
                                    "E2EE & Lock routed fail-closed to audited Rust FFI (rev $persistenceRev)"
                                } else {
                                    "Crypto TCB unverified — encrypted notes stay fail-closed"
                                },
                                style = MaterialTheme.typography.labelMedium,
                            )
                        }
                    }

                    if (hostStatusJson.isNotEmpty()) {
                        Surface(color = MaterialTheme.colorScheme.surfaceVariant, modifier = Modifier.fillMaxWidth()) {
                            Text(
                                text = hostStatusJson,
                                modifier = Modifier.padding(10.dp),
                                style = MaterialTheme.typography.labelSmall,
                            )
                        }
                    }

                    // Auxiliary view switcher row (all 6 canonical auxiliary views)
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .horizontalScroll(rememberScrollState()),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        BrulionAuxiliaryView.entries.forEach { aux ->
                            val selected = activeAuxiliary == aux
                            Surface(
                                color = if (selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.surfaceVariant,
                                modifier = Modifier
                                    .defaultMinSize(minHeight = BrulionTokens.MinTouchTarget)
                                    .clickable {
                                        activeAuxiliary = if (selected) null else aux
                                        if (aux == BrulionAuxiliaryView.LogsView) {
                                            runHostCheck("diag_get_logs")
                                        }
                                    },
                            ) {
                                Box(Modifier.padding(horizontal = 10.dp), contentAlignment = Alignment.Center) {
                                    Text(
                                        aux.label,
                                        color = if (selected) MaterialTheme.colorScheme.onPrimary else MaterialTheme.colorScheme.onSurface,
                                        style = MaterialTheme.typography.labelSmall,
                                    )
                                }
                            }
                        }
                    }

                    val currentAux = activeAuxiliary
                    if (currentAux != null) {
                        when (currentAux) {
                            BrulionAuxiliaryView.DrawingBoard -> {
                                Text("DrawingBoard (Compose Canvas)", style = MaterialTheme.typography.titleMedium)
                                val activePts = remember { mutableStateListOf<Offset>() }
                                val accent = MaterialTheme.colorScheme.primary
                                Canvas(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .weight(1f)
                                        .background(MaterialTheme.colorScheme.surface)
                                        .pointerInput(Unit) {
                                            detectDragGestures(
                                                onDragStart = { activePts.clear(); activePts.add(it) },
                                                onDrag = { change, _ -> change.consume(); activePts.add(change.position) },
                                                onDragEnd = {
                                                    if (activePts.isNotEmpty()) {
                                                        strokes.add(activePts.toList())
                                                        activePts.clear()
                                                    }
                                                },
                                                onDragCancel = { activePts.clear() },
                                            )
                                        },
                                ) {
                                    val drawList: (List<Offset>) -> Unit = { pts ->
                                        if (pts.size > 1) {
                                            val path = Path().apply {
                                                moveTo(pts[0].x, pts[0].y)
                                                for (i in 1 until pts.size) lineTo(pts[i].x, pts[i].y)
                                            }
                                            drawPath(path, accent, style = Stroke(4f, cap = StrokeCap.Round, join = StrokeJoin.Round))
                                        }
                                    }
                                    strokes.forEach(drawList)
                                    drawList(activePts)
                                }
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    Button(onClick = { if (strokes.isNotEmpty()) strokes.removeAt(strokes.lastIndex) }) { Text("Undo") }
                                    Button(onClick = { strokes.clear() }) { Text("Clear") }
                                    Button(onClick = { activeAuxiliary = null }) { Text("Close") }
                                }
                            }
                            BrulionAuxiliaryView.ScanView -> {
                                Text("ScanView — external vision runtime required (no CAMERA permission).")
                                Button(onClick = { runHostCheck("docscan_detect_corners") }) { Text("Check scanner runtime") }
                            }
                            BrulionAuxiliaryView.BackupsView -> {
                                Text("BackupsView — live Blood backups.list / backups.create.")
                                Button(onClick = {
                                    val rep = BrulionJniBridge.rpc(sessionHandle, "backups.create", "{}")
                                    hostStatusJson = "backups.create: ${rep.json.take(180)}"
                                }) { Text("Create backup") }
                            }
                            BrulionAuxiliaryView.LogsView -> {
                                Text("LogsView — live Blood diagnostics (diag_get_logs).")
                                Button(onClick = { runHostCheck("diag_get_logs") }) { Text("Refresh logs") }
                            }
                            BrulionAuxiliaryView.StartView -> {
                                Text("StartView — Brulion Android local vault ready (rev $persistenceRev).")
                            }
                            BrulionAuxiliaryView.IntroView -> {
                                Text("IntroView — Offline-first Markdown + Rust E2EE TCB + Nocny 2.")
                            }
                        }
                    } else {
                        when (destination) {
                            BrulionDestination.Search -> {
                                Row(
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    OutlinedTextField(
                                        value = searchQuery,
                                        onValueChange = { searchQuery = it },
                                        label = { Text("Search vault") },
                                        modifier = Modifier.weight(1f),
                                    )
                                    Button(
                                        onClick = { runSearch() },
                                        modifier = Modifier.defaultMinSize(
                                            minWidth = BrulionTokens.ComfortableTouchTarget,
                                            minHeight = BrulionTokens.ComfortableTouchTarget,
                                        ),
                                    ) {
                                        Text("Find")
                                    }
                                }
                                Text(searchResultsJson, style = MaterialTheme.typography.bodySmall)
                            }

                            BrulionDestination.Settings -> {
                                Column(
                                    modifier = Modifier
                                        .weight(1f)
                                        .verticalScroll(rememberScrollState()),
                                    verticalArrangement = Arrangement.spacedBy(10.dp),
                                ) {
                                    Row(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .horizontalScroll(rememberScrollState()),
                                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                                    ) {
                                        BrulionSettingsSection.entries.forEach { sec ->
                                            val sel = activeSettingsSection == sec
                                            Surface(
                                                color = if (sel) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.surfaceVariant,
                                                modifier = Modifier
                                                    .defaultMinSize(minHeight = BrulionTokens.MinTouchTarget)
                                                    .clickable { activeSettingsSection = sec },
                                            ) {
                                                Box(Modifier.padding(horizontal = 10.dp), contentAlignment = Alignment.Center) {
                                                    Text(
                                                        sec.label,
                                                        color = if (sel) MaterialTheme.colorScheme.onPrimary else MaterialTheme.colorScheme.onSurface,
                                                        style = MaterialTheme.typography.labelSmall,
                                                    )
                                                }
                                            }
                                        }
                                    }

                                    when (activeSettingsSection) {
                                        BrulionSettingsSection.Appearance -> {
                                            Row(
                                                modifier = Modifier
                                                    .fillMaxWidth()
                                                    .defaultMinSize(minHeight = BrulionTokens.ComfortableTouchTarget),
                                                verticalAlignment = Alignment.CenterVertically,
                                                horizontalArrangement = Arrangement.SpaceBetween,
                                            ) {
                                                Text("Nocny 2 Dark Surface")
                                                Switch(checked = darkTheme, onCheckedChange = { darkTheme = it })
                                            }
                                        }
                                        BrulionSettingsSection.Language -> {
                                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                                listOf("en", "pl", "de").forEach { code ->
                                                    Button(onClick = {
                                                        locale = code
                                                        BrulionJniBridge.uiAction(
                                                            sessionHandle,
                                                            "{\"action\":\"set_locale\",\"locale\":\"$code\"}",
                                                        )
                                                    }) {
                                                        Text(code.uppercase())
                                                    }
                                                }
                                            }
                                            val pluralSample = BrulionJniBridge.i18nTranslate(locale, "count.tasks", 23L)
                                            Text("Blood i18n plural (23): $pluralSample")
                                        }
                                        BrulionSettingsSection.Sync -> {
                                            Button(onClick = { runHostCheck("github_sync_now") }) {
                                                Text("Test github_sync_now (fail-closed)")
                                            }
                                        }
                                        else -> {
                                            Text("Section: ${activeSettingsSection.key} (${activeSettingsSection.label})")
                                        }
                                    }
                                    Text("ABI version: ${BrulionJniBridge.abiVersion()}")
                                    Text("Persistence rev: $persistenceRev")
                                    Text("All 21 destinations: ${BrulionDestination.entries.joinToString { it.label }}")
                                    Text("All 20 settings sections: ${BrulionSettingsSection.entries.joinToString { it.key }}")
                                    Text("All 6 auxiliary views: ${BrulionAuxiliaryView.entries.joinToString { it.key }}")
                                    Text("UI state: ${uiStateJson.take(280)}", style = MaterialTheme.typography.bodySmall)
                                }
                            }

                            else -> {
                                OutlinedTextField(
                                    value = editorText,
                                    onValueChange = { editorText = it },
                                    label = { Text("${destination.label} · $activePageId") },
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .weight(1f),
                                )
                                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                                    Button(
                                        onClick = { saveCurrentNote() },
                                        modifier = Modifier.defaultMinSize(
                                            minWidth = BrulionTokens.ComfortableTouchTarget,
                                            minHeight = BrulionTokens.ComfortableTouchTarget,
                                        ),
                                    ) {
                                        Text("Save Note")
                                    }
                                    Button(
                                        onClick = {
                                            BrulionJniBridge.rpc(
                                                sessionHandle,
                                                "tasks.toggle",
                                                "{\"pageId\":\"$activePageId\",\"lineIdx\":2}",
                                            )
                                            eventsJson = BrulionJniBridge.pollEvents(sessionHandle)
                                            persistenceRev = BrulionJniBridge.persistenceRev(sessionHandle)
                                        },
                                        modifier = Modifier.defaultMinSize(
                                            minWidth = BrulionTokens.ComfortableTouchTarget,
                                            minHeight = BrulionTokens.ComfortableTouchTarget,
                                        ),
                                    ) {
                                        Text("Toggle Task")
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if (isPhone) {
                Scaffold(
                    topBar = {
                        TopAppBar(title = { Text("Brulion · ${destination.label}") })
                    },
                    bottomBar = {
                        NavigationBar(containerColor = MaterialTheme.colorScheme.surface) {
                            PhonePrimaryDestinations.forEach { dest ->
                                val icon = when (dest) {
                                    BrulionDestination.Journal -> Icons.Filled.Book
                                    BrulionDestination.Tasks -> Icons.Filled.CheckBox
                                    BrulionDestination.Search -> Icons.Filled.Search
                                    BrulionDestination.Agents -> Icons.Filled.AutoAwesome
                                    else -> Icons.Filled.Settings
                                }
                                NavigationBarItem(
                                    selected = destination == dest,
                                    onClick = { selectDestination(dest) },
                                    icon = { Icon(icon, contentDescription = dest.label) },
                                    label = { Text(dest.label) },
                                )
                            }
                        }
                    },
                ) { innerPadding ->
                    workspaceContent(Modifier.padding(innerPadding))
                }
            } else {
                Row(modifier = Modifier.fillMaxSize()) {
                    NavigationRail(
                        containerColor = if (darkTheme) BrulionTokens.Nocny2BgRail else BrulionTokens.Papier2BgRail,
                        modifier = Modifier
                            .fillMaxHeight()
                            .verticalScroll(rememberScrollState()),
                    ) {
                        BrulionDestination.entries.forEach { dest ->
                            NavigationRailItem(
                                selected = destination == dest,
                                onClick = { selectDestination(dest) },
                                icon = {
                                    Icon(
                                        imageVector = when (dest) {
                                            BrulionDestination.Journal -> Icons.Filled.Book
                                            BrulionDestination.Tasks -> Icons.Filled.CheckBox
                                            BrulionDestination.Search -> Icons.Filled.Search
                                            BrulionDestination.Agents -> Icons.Filled.AutoAwesome
                                            BrulionDestination.Settings -> Icons.Filled.Settings
                                            else -> Icons.Filled.Description
                                        },
                                        contentDescription = dest.label,
                                    )
                                },
                                label = { Text(dest.label) },
                            )
                        }
                    }

                    Column(
                        modifier = Modifier
                            .width(BrulionTokens.TreeWidth)
                            .fillMaxHeight()
                            .background(MaterialTheme.colorScheme.surface)
                            .padding(12.dp),
                    ) {
                        Text("Pages", style = MaterialTheme.typography.titleSmall)
                        Spacer(modifier = Modifier.height(8.dp))
                        Text(treeJson, style = MaterialTheme.typography.bodySmall)
                        Spacer(modifier = Modifier.height(12.dp))
                        Text("Events", style = MaterialTheme.typography.titleSmall)
                        Text(eventsJson, style = MaterialTheme.typography.bodySmall)
                    }

                    workspaceContent(Modifier.weight(1f))
                }
            }
        }
    }
}

private fun escapeJson(raw: String): String =
    raw.replace("\\", "\\\\")
        .replace("\"", "\\\"")
        .replace("\n", "\\n")
        .replace("\r", "\\r")
        .replace("\t", "\\t")
