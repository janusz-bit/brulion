package io.github.januszbit.brulion

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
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
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

private val PhonePrimaryDestinations = listOf(
    BrulionDestination.Notes,
    BrulionDestination.Journal,
    BrulionDestination.Tasks,
    BrulionDestination.Search,
    BrulionDestination.Settings,
)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BrulionComposeApp() {
    var darkTheme by remember { mutableStateOf(true) }
    var destination by remember { mutableStateOf(BrulionDestination.Notes) }
    var activePageId by remember { mutableStateOf("Welcome.md") }
    var editorText by remember {
        mutableStateOf("# Brulion Android\n\n- [ ] Test Nocny 2 on Compose\n- [ ] Verify Rust-TCB E2EE delegation\n")
    }
    var searchQuery by remember { mutableStateOf("") }
    var searchResultsJson by remember { mutableStateOf("[]") }
    var treeJson by remember { mutableStateOf("{}") }
    var eventsJson by remember { mutableStateOf("[]") }
    var persistenceRev by remember { mutableLongStateOf(0L) }
    var cryptoTcbVerified by remember { mutableStateOf(false) }

    val sessionHandle = remember {
        val h = BrulionJniBridge.openMemory(BrulionJniBridge.PLATFORM_ANDROID)
        BrulionJniBridge.rpc(h, "vault.create", "{\"path\":\"/notatki-android\"}")
        val escaped = editorText.replace("\\", "\\\\").replace("\"", "\\\"").replace("\n", "\\n")
        BrulionJniBridge.rpc(h, "page.create", "{\"path\":\"$activePageId\",\"content\":\"$escaped\"}")
        cryptoTcbVerified = BrulionJniBridge.verifyRustCryptoTcb(h)
        treeJson = BrulionJniBridge.rpc(h, "tree.list", "{}").json
        eventsJson = BrulionJniBridge.pollEvents(h)
        persistenceRev = BrulionJniBridge.persistenceRev(h)
        h
    }

    DisposableEffect(sessionHandle) {
        onDispose {
            BrulionJniBridge.close(sessionHandle)
        }
    }

    fun saveCurrentNote() {
        val escaped = editorText.replace("\\", "\\\\").replace("\"", "\\\"").replace("\n", "\\n")
        BrulionJniBridge.rpc(
            sessionHandle,
            "page.write",
            "{\"pageId\":\"$activePageId\",\"content\":\"$escaped\"}",
        )
        eventsJson = BrulionJniBridge.pollEvents(sessionHandle)
        persistenceRev = BrulionJniBridge.persistenceRev(sessionHandle)
    }

    fun runSearch() {
        val escaped = searchQuery.replace("\\", "\\\\").replace("\"", "\\\"")
        searchResultsJson = BrulionJniBridge.rpc(
            sessionHandle,
            "search.query",
            "{\"query\":\"$escaped\"}",
        ).json
    }

    BrulionTheme(darkTheme = darkTheme) {
        BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
            val isPhone = maxWidth < BrulionTokens.PhoneMaxExclusive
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
                            Text("ABI version: ${BrulionJniBridge.abiVersion()}")
                            Text("Persistence rev: $persistenceRev")
                            Text("All 13 destinations: ${BrulionDestination.entries.joinToString { it.label }}")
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

            if (isPhone) {
                // Phone (< 600.dp): bottom pill NavigationBar, sidebars collapsed to sheets
                Scaffold(
                    topBar = {
                        TopAppBar(title = { Text("Brulion · ${destination.label}") })
                    },
                    bottomBar = {
                        NavigationBar(containerColor = MaterialTheme.colorScheme.surface) {
                            PhonePrimaryDestinations.forEach { dest ->
                                val icon = when (dest) {
                                    BrulionDestination.Notes -> Icons.Filled.Description
                                    BrulionDestination.Journal -> Icons.Filled.Book
                                    BrulionDestination.Tasks -> Icons.Filled.CheckBox
                                    BrulionDestination.Search -> Icons.Filled.Search
                                    else -> Icons.Filled.Settings
                                }
                                NavigationBarItem(
                                    selected = destination == dest,
                                    onClick = { destination = dest },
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
                // Tablet / Foldable (>= 600.dp): NavigationRail + Page Tree + Content Pane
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
                                onClick = { destination = dest },
                                icon = {
                                    Icon(
                                        imageVector = when (dest) {
                                            BrulionDestination.Journal -> Icons.Filled.Book
                                            BrulionDestination.Tasks -> Icons.Filled.CheckBox
                                            BrulionDestination.Search -> Icons.Filled.Search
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
