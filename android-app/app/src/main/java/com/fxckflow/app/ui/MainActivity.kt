package com.fxckflow.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.produceState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.style.TextOverflow
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.compose.foundation.border
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.HelpOutline
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import com.fxckflow.app.R
import com.fxckflow.app.BuildConfig
import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import com.fxckflow.app.FxckFlowSettings
import com.fxckflow.app.HistoryEntry
import com.fxckflow.app.HistoryHelpers
import com.fxckflow.app.HistorySourceFilter
import com.fxckflow.app.SessionCredentialHolder
import com.fxckflow.app.SettingsStore
import com.fxckflow.app.local.WhisperOffline
import com.fxckflow.app.service.FxckFlowAccessibilityService
import com.fxckflow.app.service.FxckFlowService
import com.fxckflow.rust.FxckFlowNativeBridge
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.flow.collect
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

class MainActivity : ComponentActivity() {

    private var permissionEpoch by mutableIntStateOf(0)
    override fun onResume() { super.onResume(); permissionEpoch++ }

    private val micPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions(),
    ) { permissionEpoch++ }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        SessionCredentialHolder.loadBundledTestKey(this)
        WindowCompat.setDecorFitsSystemWindows(window, false)
        WindowInsetsControllerCompat(window, window.decorView).apply {
            isAppearanceLightStatusBars = true
            isAppearanceLightNavigationBars = true
        }
        FxckFlowNativeBridge.nativeInitStorage(getDatabasePath("fxckflow.db").absolutePath)

        setContent {
            MaterialTheme(
                colorScheme = lightColorScheme(
                    primary = Pine, onPrimary = Color.White, primaryContainer = Mint,
                    onPrimaryContainer = Ink, onSurface = Ink, surface = Paper,
                    surfaceVariant = Foam, onSurfaceVariant = Muted,
                    background = CanvasTone, onBackground = Ink, outline = Outline,
                ),
            ) {
                FxckFlowApp(
                    hasMicPermission = { permissionEpoch;
                        ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED
                    },
                    hasOverlayPermission = { permissionEpoch; Settings.canDrawOverlays(this) },
                    hasAccessibilityEnabled = { permissionEpoch; FxckFlowAccessibilityService.instance != null },
                    onRequestMic = {
                        val perms = buildList {
                            add(Manifest.permission.RECORD_AUDIO)
                            if (Build.VERSION.SDK_INT >= 33) add(Manifest.permission.POST_NOTIFICATIONS)
                        }.toTypedArray()
                        micPermissionLauncher.launch(perms)
                    },
                    onOpenOverlaySettings = {
                        startActivity(Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:$packageName")))
                    },
                    onOpenAccessibilitySettings = {
                        startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS))
                    },
                    onStartBubble = {
                        startForegroundService(Intent(this, FxckFlowService::class.java).setAction(FxckFlowService.ACTION_RESUME_BUBBLE))
                    },
                    onStopBubble = {
                        stopService(Intent(this, FxckFlowService::class.java))
                    },
                    initialSettings = SettingsStore.load(this),
                    onSaveSettings = { SettingsStore.save(this, it) },
                )
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun FxckFlowApp(
    hasMicPermission: () -> Boolean,
    hasOverlayPermission: () -> Boolean,
    hasAccessibilityEnabled: () -> Boolean,
    onRequestMic: () -> Unit,
    onOpenOverlaySettings: () -> Unit,
    onOpenAccessibilitySettings: () -> Unit,
    onStartBubble: () -> Unit,
    onStopBubble: () -> Unit,
    initialSettings: FxckFlowSettings,
    onSaveSettings: (FxckFlowSettings) -> Unit,
) {
    var tab by rememberSaveable { mutableIntStateOf(0) }
    val active by FxckFlowService.isRunning.collectAsState()
    val snoozed by FxckFlowService.isSnoozed.collectAsState()
    var cfg by remember { mutableStateOf(initialSettings) }
    var keyEpoch by remember { mutableIntStateOf(0) }
    val saveable = rememberSaveableStateHolder()
    val labels = remember { listOf("Home", "History", "Library", "Settings") }
    val icons = remember { listOf(Icons.Default.Home, Icons.Default.History, Icons.Default.Bookmarks, Icons.Default.Settings) }
    val navIndex = if (tab == 10) 0 else tab.coerceAtMost(3)
    val backTo = when (tab) { 5, 6 -> 4; 10 -> 0; else -> 3 }
    BackHandler(enabled = tab > 3) { tab = backTo }
    val context = androidx.compose.ui.platform.LocalContext.current
    val buildName by produceState("", context) {
        value = withContext(Dispatchers.IO) {
            runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName.orEmpty() }.getOrDefault("")
        }
    }
    // Cache data outside the screen composition; show the last snapshot instantly while refreshing.
    var history by remember { mutableStateOf<List<HistoryEntry>?>(null) }
    LaunchedEffect(tab) {
        if (tab == 1 || history == null) {
            val records = withContext(Dispatchers.IO) { fetchHistory() }
            history = records
        }
    }
    val view = LocalView.current
    val refreshVotes = remember(view) { RefreshVotes(view) }
    Surface(color = CanvasTone) {
        Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
            Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 18.dp, top = 8.dp, bottom = 10.dp)
                .heightIn(min = 46.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.size(37.dp).clip(RoundedCornerShape(12.dp)).background(DeepGreen), contentAlignment = Alignment.Center) {
                    Icon(painterResource(R.drawable.fxckflow_brand_mark), null, tint = Mint, modifier = Modifier.size(28.dp))
                }
                Spacer(Modifier.width(10.dp))
                Text("FxckFlow", color = Ink, fontSize = 23.sp, letterSpacing = (-.7).sp, fontWeight = FontWeight.Bold)
                Spacer(Modifier.weight(1f))
                if (tab > 3) TextButton(onClick = { tab = backTo }) { Text("Back") }
                else Text(if (BuildConfig.PRIVATE_BETA_TOOLS) "Dev build" else "v$buildName", color = Pine, style = MaterialTheme.typography.labelMedium,
                    modifier = Modifier.background(Foam, RoundedCornerShape(100)).padding(horizontal = 10.dp, vertical = 5.dp))
            }
            Box(Modifier.weight(1f).fillMaxWidth().clipToBounds()) {
                Box(Modifier.fillMaxSize().padding(horizontal = 20.dp)) {
                    saveable.SaveableStateProvider(tab) {
                        when (tab) {
                            0 -> HomeDeck(hasMicPermission(), hasOverlayPermission(), hasAccessibilityEnabled(),
                                onRequestMic, onOpenOverlaySettings, onOpenAccessibilitySettings, onStartBubble, onStopBubble,
                                active, snoozed, cfg.useLocalMockAsr, (keyEpoch >= 0 && SessionCredentialHolder.keyFor(cfg.withFixedCloudRoutes().wsUrl).isNotBlank()), cfg.enableLocalDictation, { tab = 10 }, { tab = 8 }, { tab = 13 })
                            1 -> HistoryScreen(history, refreshVotes) { history = it }
                            2 -> DictionaryAndSnippetsScreen()
                            3 -> SettingsIndex(buildName, (keyEpoch >= 0 && SessionCredentialHolder.keyFor(cfg.withFixedCloudRoutes().wsUrl).isNotBlank()), { tab = it })
                            4 -> LazyColumn(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                                item { ScreenIntro("PRIVATE BETA TOOLS", "Diagnostics", "Connection details and local test controls.") }
                                item { OutlinedButton(onClick = { tab = 5 }) { Text("Open provider settings") } }
                                item { OutlinedButton(onClick = { tab = 6 }) { Text("Streaming self-test") } }
                            }
                            5 -> StylesAndSettingsScreen(cfg) { cfg = it; onSaveSettings(it) }
                            6 -> HomeScreen(hasMicPermission(), hasOverlayPermission(), hasAccessibilityEnabled(),
                                onRequestMic, onOpenOverlaySettings, onOpenAccessibilitySettings, onStartBubble, onStopBubble)
                            7 -> WritingSettings()
                            8 -> OfflineSettings(cfg) { cfg = it; onSaveSettings(it) }
                            9 -> BubbleSettings(cfg) { cfg = it; onSaveSettings(it) }
                            10, 11 -> GettingStartedScreen(onHome = { tab = 0 })
                            12 -> VoiceModeSettings(cfg) { cfg = it; onSaveSettings(it) }
                            13 -> GeminiApiKeyScreen(onKeyChanged = { keyEpoch++ }, onOpenOffline = { tab = 8 })
                        }
                    }
                }
            }
            val nav = RoundedCornerShape(26.dp)
            Box(Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 7.dp).clip(nav)
                .background(Paper).border(1.dp, Divider, nav)) {
                Row(Modifier.fillMaxWidth().padding(5.dp)) {
                    labels.forEachIndexed { idx, label ->
                        val selected = idx == navIndex
                        NavCell(label, icons[idx], selected, Modifier.weight(1f), onClick = { tab = idx })
                    }
                }
            }
        }
    }
}

@Composable
private fun NavCell(label: String, icon: ImageVector, selected: Boolean, modifier: Modifier, onClick: () -> Unit) {
    Column(
        modifier.heightIn(min = 55.dp).clip(RoundedCornerShape(16.dp))
            .selectable(selected, role = Role.Tab, onClick = onClick)
            .padding(horizontal = 4.dp, vertical = 4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
    ) {
        // Each tab owns the same fixed icon slot. Selection changes paint, not layout.
        Box(
            Modifier.size(width = 46.dp, height = 28.dp)
                .background(if (selected) Foam else Color.Transparent, RoundedCornerShape(14.dp)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(icon, null, tint = if (selected) Pine else Muted, modifier = Modifier.size(20.dp))
        }
        Text(label, color = if (selected) Pine else Muted, fontSize = 11.sp,
            fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

private class RefreshVotes(private val view: android.view.View) {
    private var scrolling = false
    private var high = false
    fun scroll(active: Boolean) { scrolling = active; sync() }
    private fun sync() {
        val wanted = scrolling
        if (high == wanted) return
        high = wanted
        if (Build.VERSION.SDK_INT >= 35) {
            view.setRequestedFrameRate(if (wanted) android.view.View.REQUESTED_FRAME_RATE_CATEGORY_HIGH
                else android.view.View.REQUESTED_FRAME_RATE_CATEGORY_NO_PREFERENCE)
        }
    }
}
@Composable
private fun HomeScreen(
    micGranted: Boolean,
    overlayGranted: Boolean,
    axEnabled: Boolean,
    onRequestMic: () -> Unit,
    onOpenOverlaySettings: () -> Unit,
    onOpenAccessibilitySettings: () -> Unit,
    onStartBubble: () -> Unit,
    onStopBubble: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    var statsRefresh by remember { mutableIntStateOf(0) }
    var selfTestOutput by remember { mutableStateOf("") }
    var offlineTest by remember { mutableStateOf("") }
    val context = androidx.compose.ui.platform.LocalContext.current

    val stats = remember(statsRefresh) {
        runCatching { JSONObject(FxckFlowNativeBridge.nativeGetStats()) }.getOrNull()
    }
    val totalWords = stats?.optLong("total_words", 0L) ?: 0L
    val totalCount = stats?.optLong("total_transcriptions", 0L) ?: 0L
    val avgWpm = stats?.optLong("average_wpm", 0L) ?: 0L

    LazyColumn(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        item {
            Card(modifier = Modifier.fillMaxWidth()) {
                Column(modifier = Modifier.padding(16.dp)) {
                    Text("FxckFlow Usage (SQLite in Rust)", style = MaterialTheme.typography.titleMedium)
                    Spacer(Modifier.height(4.dp))
                    Text(if (avgWpm > 0) "$totalWords words across $totalCount dictations \u00B7 $avgWpm WPM" else "$totalWords words across $totalCount dictations")
                }
            }
        }
        item { PermissionRow("1. Microphone Permission", micGranted, "Grant", onRequestMic) }
        item { PermissionRow("2. Display Over Other Apps", overlayGranted, "Enable", onOpenOverlaySettings) }
        item { PermissionRow("3. Accessibility Service", axEnabled, "Enable", onOpenAccessibilitySettings) }
        item {
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Button(onClick = onStartBubble) { Text("Start FxckFlow Bubble") }
                OutlinedButton(onClick = onStopBubble) { Text("Stop Bubble") }
            }
        }
        item {
            Card(modifier = Modifier.fillMaxWidth()) {
                Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("Local Gemini Live Wire Self-Test", style = MaterialTheme.typography.titleSmall)
                    OutlinedButton(onClick = {
                        selfTestOutput = "Running Rust Gemini Live mock stream..."
                        scope.launch {
                            val res = withContext(Dispatchers.IO) {
                                val mockUrl = FxckFlowNativeBridge.nativeStartLocalMockAsr(
                                    "FxckFlow Gemini Live pipeline verified locally.",
                                )
                                val streamCfg = FxckFlowSettings().toStreamingRustJson(mockUrl, generation = 1L)
                                val startRes = FxckFlowNativeBridge.nativeStartStreaming(streamCfg)
                                val startOk = runCatching { JSONObject(startRes).optBoolean("ok", false) }.getOrDefault(false)
                                if (!startOk) {
                                    "start failed (url=$mockUrl): $startRes"
                                } else {
                                    val pcm = ByteArray(1280) { 0x18 }
                                    repeat(4) {
                                        FxckFlowNativeBridge.nativePushStreamingPcm(pcm)
                                        Thread.sleep(30)
                                    }
                                    FxckFlowNativeBridge.nativeFinishStreamingAndProcess(
                                        FxckFlowSettings().toRestRustJson(""),
                                        "\"dictate\"",
                                        "English",
                                        "com.whatsapp",
                                        null,
                                        160L,
                                        System.currentTimeMillis(),
                                    )
                                }
                            }
                            selfTestOutput = res
                            statsRefresh++
                        }
                    }) {
                        Text("Run Streaming Self-Test")
                    }
                    if (selfTestOutput.isNotEmpty()) {
                        Text(selfTestOutput, style = MaterialTheme.typography.bodySmall)
                    }
                    OutlinedButton(enabled = offlineTest != "Checking offline…", onClick = {
                        offlineTest = "Checking offline…"
                        scope.launch {
                            offlineTest = withContext(Dispatchers.IO) {
                                val fixture = java.io.File(context.filesDir, "qa_sample.pcm")
                                if (!fixture.exists()) "No offline QA fixture."
                                else runCatching { WhisperOffline.decode(context, fixture.readBytes()) }
                                    .getOrNull() ?: "Offline engine did not recognize the fixture."
                            }
                        }
                    }) { Text("Run Offline Self-Test") }
                    if (offlineTest.isNotEmpty()) {
                        Text(offlineTest, style = MaterialTheme.typography.bodySmall)
                    }
                }
            }
        }
    }
}

@Composable
private fun PermissionRow(title: String, granted: Boolean, actionLabel: String, onClick: () -> Unit) {
    Card(modifier = Modifier.fillMaxWidth()) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
            modifier = Modifier.fillMaxWidth().padding(14.dp),
        ) {
            Column {
                Text(title, style = MaterialTheme.typography.bodyLarge)
                Text(if (granted) "Ready" else "Required", style = MaterialTheme.typography.bodySmall)
            }
            if (!granted) {
                Button(onClick = onClick) { Text(actionLabel) }
            }
        }
    }
}

private fun fetchHistory(limit: Int = 200): List<HistoryEntry> =
    HistoryHelpers.parseHistoryJson(
        runCatching { FxckFlowNativeBridge.nativeListHistory(limit) }.getOrDefault("[]"),
    )

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun HistoryScreen(
    entries: List<HistoryEntry>?,
    refresh: RefreshVotes,
    onEntriesChanged: (List<HistoryEntry>) -> Unit,
) {
    val clipboard = LocalClipboardManager.current
    val scope = rememberCoroutineScope()
    val listState = rememberLazyListState()
    var query by rememberSaveable { mutableStateOf("") }
    var sourceFilter by rememberSaveable { mutableStateOf(HistorySourceFilter.ALL) }
    var confirmClear by remember { mutableStateOf(false) }
    var exportedNotice by remember { mutableStateOf(false) }

    val filtered = remember(entries, query, sourceFilter) {
        entries?.let { HistoryHelpers.filterEntries(it, query, sourceFilter) }
    }

    LaunchedEffect(listState, refresh) {
        snapshotFlow { listState.isScrollInProgress }.collect { refresh.scroll(it) }
    }
    DisposableEffect(refresh) { onDispose { refresh.scroll(false) } }

    LazyColumn(
        Modifier.fillMaxSize(),
        state = listState,
        verticalArrangement = Arrangement.spacedBy(10.dp),
        contentPadding = PaddingValues(top = 3.dp, bottom = 18.dp),
    ) {
        item(key = "history-header") {
            ScreenIntro("YOUR WORDS", "History", "Search, filter, copy, or export your recent dictations.")
        }
        if (entries != null && entries.isNotEmpty()) {
            item(key = "history-controls") {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedTextField(
                        value = query,
                        onValueChange = { query = it; confirmClear = false; exportedNotice = false },
                        placeholder = { Text("Search dictations...") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                        trailingIcon = if (query.isNotEmpty()) {
                            { TextButton(onClick = { query = "" }) { Text("Clear") } }
                        } else null,
                    )
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        FilterChip(
                            selected = sourceFilter == HistorySourceFilter.ALL,
                            onClick = { sourceFilter = HistorySourceFilter.ALL; exportedNotice = false },
                            label = { Text("All (${entries.size})") },
                        )
                        FilterChip(
                            selected = sourceFilter == HistorySourceFilter.CLOUD,
                            onClick = { sourceFilter = HistorySourceFilter.CLOUD; exportedNotice = false },
                            label = { Text("Cloud") },
                        )
                        FilterChip(
                            selected = sourceFilter == HistorySourceFilter.ON_DEVICE,
                            onClick = { sourceFilter = HistorySourceFilter.ON_DEVICE; exportedNotice = false },
                            label = { Text("On device") },
                        )
                        FilterChip(
                            selected = exportedNotice,
                            onClick = {
                                val md = HistoryHelpers.formatMarkdownExport(filtered.orEmpty())
                                if (md.isNotEmpty()) {
                                    clipboard.setText(AnnotatedString(md))
                                    exportedNotice = true
                                }
                            },
                            label = { Text(if (exportedNotice) "Copied MD" else "Export MD") },
                        )
                        FilterChip(
                            selected = confirmClear,
                            onClick = {
                                if (!confirmClear) {
                                    confirmClear = true
                                } else {
                                    confirmClear = false
                                    scope.launch {
                                        withContext(Dispatchers.IO) {
                                            runCatching { FxckFlowNativeBridge.nativeClearHistory() }
                                        }
                                        onEntriesChanged(emptyList())
                                    }
                                }
                            },
                            label = { Text(if (confirmClear) "Tap to clear" else "Clear all") },
                        )
                    }
                }
            }
        }
        if (entries == null) {
            item { LinearProgressIndicator(modifier = Modifier.fillMaxWidth()) }
        } else if (entries.isEmpty()) {
            item {
                GlassPanel {
                    Text("No dictations yet", color = Mist, fontWeight = FontWeight.SemiBold)
                    Text("Finished dictations will appear here.", color = Muted)
                }
            }
        } else if (filtered.isNullOrEmpty()) {
            item {
                GlassPanel {
                    Text("No matching dictations", color = Mist, fontWeight = FontWeight.SemiBold)
                    Text("Try a different search term or source filter.", color = Muted)
                }
            }
        } else {
            items(filtered, key = { "entry-" + it.key }, contentType = { "dictation" }) { entry ->
                var expanded by rememberSaveable { mutableStateOf(false) }
                val longEntry = entry.text.length > 128 || entry.text.count { it == '\n' } >= 3
                Column(
                    Modifier.fillMaxWidth()
                        .background(Paper, HistoryShape)
                        .padding(start = 15.dp, end = 10.dp, top = 13.dp),
                ) {
                    Text(
                        entry.text,
                        color = Ink,
                        style = MaterialTheme.typography.bodyLarge,
                        modifier = Modifier.padding(end = 5.dp),
                        maxLines = if (expanded || !longEntry) Int.MAX_VALUE else 3,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            "${entry.source} · ${entry.words} words",
                            color = Muted,
                            style = MaterialTheme.typography.bodySmall,
                            modifier = Modifier.weight(1f),
                        )
                        if (longEntry) HistoryAction(if (expanded) "Less" else "More") { expanded = !expanded }
                        HistoryAction("Copy") { clipboard.setText(AnnotatedString(entry.text)) }
                              if (entry.id >= 0L) {
                            HistoryAction("Delete") {
                                scope.launch {
                                    withContext(Dispatchers.IO) {
                                        runCatching { FxckFlowNativeBridge.nativeDeleteHistoryItem(entry.id) }
                                    }
                                    onEntriesChanged(entries.filterNot { it.id == entry.id })
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

private val HistoryShape = RoundedCornerShape(16.dp)
@Composable
private fun HistoryAction(label: String, click: () -> Unit) {
    Box(Modifier.heightIn(min = 48.dp).widthIn(min = 50.dp)
        .clickable(role = Role.Button, onClick = click).padding(horizontal = 7.dp), contentAlignment = Alignment.Center) {
        Text(label, style = MaterialTheme.typography.labelLarge, color = Pine)
    }
}

@Composable
private fun DictionaryAndSnippetsScreen() {
    var snippetsMode by rememberSaveable { mutableStateOf(false) }
    var entered by rememberSaveable { mutableStateOf("") }
    var value by rememberSaveable { mutableStateOf("") }
    var tick by remember { mutableIntStateOf(0) }
    var feedback by remember { mutableStateOf("") }
    val scope = rememberCoroutineScope()
    var entries by remember { mutableStateOf<List<JSONObject>>(emptyList()) }
    var entriesReady by remember { mutableStateOf(false) }
    LaunchedEffect(tick, snippetsMode) {
        val requestedMode = snippetsMode
        entries = withContext(Dispatchers.IO) {
        val raw = runCatching {
            if (requestedMode) FxckFlowNativeBridge.nativeListSnippets() else FxckFlowNativeBridge.nativeListDictionaryWords()
        }.getOrNull()
        val arr = runCatching { JSONArray(raw ?: "[]") }.getOrDefault(JSONArray())
            (0 until arr.length()).mapNotNull { arr.optJSONObject(it) }
        }
        entriesReady = true
    }
    LazyColumn(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(14.dp),
        contentPadding = PaddingValues(bottom = 16.dp)) {
        item { ScreenIntro("WORDS THAT SOUND LIKE YOU", "Library", "Teach FxckFlow your names and shortcuts.") }
        item {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(selected = !snippetsMode, onClick = { if (snippetsMode) { snippetsMode = false; entriesReady = false; entered = ""; value = ""; feedback = "" } },
                    label = { Text("Dictionary") }, leadingIcon = { Icon(Icons.Default.Bookmarks, null, Modifier.size(16.dp)) })
                FilterChip(selected = snippetsMode, onClick = { if (!snippetsMode) { snippetsMode = true; entriesReady = false; entered = ""; value = ""; feedback = "" } },
                    label = { Text("Snippets") }, leadingIcon = { Icon(Icons.Default.AutoAwesome, null, Modifier.size(16.dp)) })
            }
        }
        item {
            GlassPanel(accent = true) {
                Eyebrow(if (snippetsMode) "VOICE SHORTCUTS" else "PERSONAL DICTIONARY")
                Text(if (snippetsMode) "Say less, write more" else "Get the spelling right", color = Mist, style = MaterialTheme.typography.titleLarge)
                Text(if (snippetsMode) "Use a short phrase to insert saved text." else "Correct names and terms you say often.", color = Muted)
                OutlinedTextField(entered, { entered = it; feedback = "" },
                    label = { Text(if (snippetsMode) "Trigger phrase" else "Spoken or misheard word") },
                    modifier = Modifier.fillMaxWidth(), singleLine = true, shape = RoundedCornerShape(14.dp))
                OutlinedTextField(value, { value = it; feedback = "" },
                    label = { Text(if (snippetsMode) "Expanded text" else "Exact spelling") },
                    modifier = Modifier.fillMaxWidth(), singleLine = !snippetsMode, shape = RoundedCornerShape(14.dp))
                Button(enabled = entered.isNotBlank() && value.isNotBlank(), onClick = {
                    val result = runCatching {
                        if (snippetsMode) FxckFlowNativeBridge.nativeUpsertSnippet(entered.trim(), value.trim(), System.currentTimeMillis())
                        else FxckFlowNativeBridge.nativeUpsertDictionaryWord(entered.trim(), value.trim(), false, System.currentTimeMillis())
                    }
                    val ok = result.isSuccess && runCatching { JSONObject(result.getOrNull().toString()).optBoolean("ok", true) }.getOrDefault(true)
                    if (ok) { entered = ""; value = ""; tick++; feedback = "Saved" } else feedback = "Could not save. Try again."
                }, modifier = Modifier.fillMaxWidth().heightIn(min = 47.dp), shape = RoundedCornerShape(15.dp)) {
                    Text(if (snippetsMode) "Save snippet" else "Save word")
                }
                if (feedback.isNotEmpty()) Text(feedback, color = Muted, style = MaterialTheme.typography.bodySmall)
            }
        }
        if (entriesReady && entries.isEmpty()) item { GlassPanel { Text(if (snippetsMode) "No snippets yet" else "No dictionary entries yet", color = Mist) } }
        items(if (entriesReady) entries else emptyList(), key = { it.optString("trigger") }, contentType = { "library-entry" }) { entry ->
            val key = entry.optString("trigger")
            val saved = entry.optString(if (snippetsMode) "expansion" else "replacement")
            GlassPanel {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f).padding(end = 8.dp)) {
                        Text(key, color = Mist, fontWeight = FontWeight.SemiBold)
                        Text(saved, color = Muted)
                    }
                    TextButton(onClick = {
                        if (snippetsMode) FxckFlowNativeBridge.nativeDeleteSnippet(key)
                        else FxckFlowNativeBridge.nativeDeleteDictionaryWord(key)
                        tick++
                    }) { Text("Delete") }
                }
            }
        }
    }
}


@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun StylesAndSettingsScreen(
    initial: FxckFlowSettings,
    onSave: (FxckFlowSettings) -> Unit,
) {
    var cfg by remember { mutableStateOf(initial) }
    var devKey by remember { mutableStateOf(SessionCredentialHolder.ephemeralDevApiKey) }
    var savedMsg by remember { mutableStateOf("") }
    var styleTick by remember { mutableIntStateOf(0) }
    val styles = remember(styleTick) {
        val arr = runCatching { JSONArray(FxckFlowNativeBridge.nativeListStylePreferences()) }.getOrNull() ?: JSONArray()
        (0 until arr.length()).map { arr.getJSONObject(it) }
    }
    val styleOptions = listOf("natural", "casual", "formal", "very_formal", "raw")

    LazyColumn(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        item {
            Text("Session Dev API Key (Memory-Only)", style = MaterialTheme.typography.titleMedium)
            OutlinedTextField(
                value = devKey,
                onValueChange = {
                    devKey = it
                    SessionCredentialHolder.ephemeralDevApiKey = it.trim()
                },
                label = { Text("Temporary Gemini API key (never saved to disk)") },
                visualTransformation = PasswordVisualTransformation(),
                modifier = Modifier.fillMaxWidth(),
            )
        }

        item {
            Text("Modes & Beta Feature Flags", style = MaterialTheme.typography.titleMedium)
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                Text("Enable Translate to text mode")
                Switch(checked = cfg.enableTranslateText, onCheckedChange = { cfg = cfg.copy(enableTranslateText = it) })
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                Text("Enable Live Interpreter (Gemini 4 Live Translate)")
                Switch(checked = cfg.enableLiveInterpreter, onCheckedChange = { cfg = cfg.copy(enableLiveInterpreter = it) })
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                Text("Enable Ask mode (Gemini 4 Live)")
                Switch(checked = cfg.enableAskMode, onCheckedChange = { cfg = cfg.copy(enableAskMode = it) })
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                Text("Show Local Dictation route (whisper.cpp)")
                Text("Manage in Settings", color = Muted)
            }
            OutlinedTextField(cfg.targetLanguage, { cfg = cfg.copy(targetLanguage = it) }, label = { Text("Translation Target Language") }, modifier = Modifier.fillMaxWidth())
        }

        item { Text("Per-App Writing Styles", style = MaterialTheme.typography.titleMedium) }
        items(styles) { item ->
            val cat = item.optString("category")
            val currentStyle = item.optString("writing_style")
            Card(modifier = Modifier.fillMaxWidth()) {
                Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(cat.replaceFirstChar { it.uppercase() }, style = MaterialTheme.typography.titleSmall)
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        styleOptions.forEach { st ->
                            FilterChip(
                                selected = st == currentStyle,
                                onClick = {
                                    FxckFlowNativeBridge.nativeSetStylePreference("\"$cat\"", "\"$st\"")
                                    styleTick++
                                },
                                label = { Text(st) },
                            )
                        }
                    }
                }
            }
        }

        item {
            Text("Bubble & Cloud Route", style = MaterialTheme.typography.titleMedium)
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                Text("Auto-hide bubble when no text field focused")
                Switch(checked = cfg.autoHideBubble, onCheckedChange = { cfg = cfg.copy(autoHideBubble = it) })
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                Text("Shake phone to undo last dictation")
                Switch(checked = cfg.enableShakeToUndo, onCheckedChange = { cfg = cfg.copy(enableShakeToUndo = it) })
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                Text("Use Local Mock Streaming Server (Offline Test)")
                Switch(checked = cfg.useLocalMockAsr, onCheckedChange = { cfg = cfg.copy(useLocalMockAsr = it) })
            }
            Spacer(Modifier.height(6.dp))
            Button(onClick = { onSave(cfg); savedMsg = "FxckFlow settings saved!" }) { Text("Save Settings") }
            if (savedMsg.isNotEmpty()) Text(savedMsg)
        }
    }
}

private val Ink = Color(0xFF142824)
private val Mist = Ink
private val Muted = Color(0xFF4E625A)
private val Pine = Color(0xFF17664F)
private val DeepGreen = Color(0xFF123D32)
private val Mint = Color(0xFFC1F5DE)
private val CanvasTone = Color(0xFFF1F5F2)
private val Foam = Color(0xFFE4F1E9)
private val Paper = Color.White
private val Divider = Color(0xFFD8E2DC)
private val Outline = Color(0xFF73887D)
private val Shell = RoundedCornerShape(21.dp)
@Composable
private fun GlassPanel(accent: Boolean = false, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxWidth().background(if (accent) Color(0xFFF0F8F2) else Paper, Shell).border(1.dp, Divider, Shell)
        .padding(16.dp), verticalArrangement = Arrangement.spacedBy(7.dp), content = content)
}

@Composable private fun Eyebrow(s: String) {
    Text(s, color = Pine, fontSize = 11.sp, fontWeight = FontWeight.Bold, letterSpacing = 1.2.sp)
}
@Composable private fun ScreenIntro(kicker: String, headline: String, body: String) {
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Eyebrow(kicker)
        Text(headline, color = Mist, fontSize = 35.sp, lineHeight = 40.sp, letterSpacing = (-1.0).sp, fontWeight = FontWeight.SemiBold)
        Text(body, color = Muted, style = MaterialTheme.typography.bodyMedium)
    }
}
@Composable private fun ModeLine(icon: ImageVector, title: String, detail: String, asset: Int? = null) {
    Row(Modifier.fillMaxWidth().padding(vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(38.dp).clip(RoundedCornerShape(12.dp)).background(Foam), contentAlignment = Alignment.Center) {
            if (asset != null) Icon(painterResource(asset), null, tint = Pine, modifier = Modifier.size(22.dp)) else Icon(icon, null, tint = Pine, modifier = Modifier.size(19.dp))
        }
        Column(Modifier.padding(start = 11.dp)) {
            Text(title, color = Mist, fontWeight = FontWeight.SemiBold)
            Text(detail, color = Muted, style = MaterialTheme.typography.bodySmall)
        }
    }
}
@Composable
private fun HomeDeck(mic: Boolean, overlay: Boolean, ax: Boolean, onMic: () -> Unit, onOverlay: () -> Unit,
                     onAx: () -> Unit, onStart: () -> Unit, onStop: () -> Unit, active: Boolean, snoozed: Boolean, mock: Boolean, hasKey: Boolean, localEnabled: Boolean, onHelp: () -> Unit, onOffline: () -> Unit, onApiKey: () -> Unit) {
    val steps = listOf(Triple("Microphone", mic, onMic), Triple("Floating bubble", overlay, onOverlay), Triple("Text insertion", ax, onAx))
    val pending = steps.firstOrNull { !it.second }
    val ready = steps.count { it.second }
    var showPermissions by rememberSaveable { mutableStateOf(false) }
    val context = androidx.compose.ui.platform.LocalContext.current
    val installed by produceState(false, context, localEnabled) {
        if (localEnabled) value = withContext(Dispatchers.IO) { WhisperOffline.installed(context) }
    }
    val localReady = localEnabled && installed
    val usageStats by produceState<Triple<Long, Long, Long>?>(null) {
        value = withContext(Dispatchers.IO) {
            runCatching {
                val obj = JSONObject(FxckFlowNativeBridge.nativeGetStats())
                Triple(
                    obj.optLong("total_words", 0L),
                    obj.optLong("total_transcriptions", 0L),
                    obj.optLong("average_wpm", 0L),
                )
            }.getOrNull()
        }
    }
    LazyColumn(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(14.dp),
        contentPadding = PaddingValues(bottom = 16.dp)) {
        item { ScreenIntro("YOUR VOICE WORKSPACE", "Make it flow.", "Speak instead of typing, in the apps you already use.") }
        item {
            GlassPanel(accent = true) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Eyebrow("QUICK DICTATION")
                        Text("Dictation bubble", color = Ink, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.SemiBold)
                    }
                    Box(Modifier.size(61.dp).background(DeepGreen, RoundedCornerShape(19.dp))
                        .border(1.dp, Color(0xFF47806E), RoundedCornerShape(19.dp)), contentAlignment = Alignment.Center) {
                        Icon(painterResource(R.drawable.fxckflow_brand_mark), "FxckFlow mark",
                            tint = Mint, modifier = Modifier.size(38.dp))
                    }
                }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Box(Modifier.size(7.dp).background(if (ready == 3) Pine else Color(0xFF975309), CircleShape))
                    Text(if (pending != null) "Setup: $ready of 3 permissions ready" else if (mock) "Local demo enabled"
                         else if (hasKey) "Online dictation ready" else if (localReady) "Local English ready" else "Choose a dictation mode",
                         color = Mist, style = MaterialTheme.typography.labelMedium)
                }
                Text(if (snoozed) "Bubble snoozed. Show it now or let it return automatically."
                     else if (pending != null) "Allow these permissions once so the mic can put words into the text field you choose."
                     else if (active) "Open any app, tap a text field, then tap the floating mic to talk. Tap it again to finish."
                     else "Turn on the mic, open a text field, and tap the floating button to speak.", color = Muted)
                Button(onClick = pending?.third ?: (if (active && !snoozed) onStop else onStart),
                    modifier = Modifier.fillMaxWidth().heightIn(min = 50.dp),
                    shape = RoundedCornerShape(16.dp),
                    colors = ButtonDefaults.buttonColors(containerColor = Pine, contentColor = Color.White)) {
                    Icon(if (active) Icons.Default.Stop else Icons.Default.Mic, null, Modifier.size(18.dp))
                    Spacer(Modifier.width(8.dp))
                    Text(pending?.let { "Set up " + it.first.lowercase() } ?: if (snoozed) "Show bubble now" else if (active) "Turn off bubble" else "Turn on bubble",
                        fontWeight = FontWeight.SemiBold)
                }
                usageStats?.takeIf { it.second > 0L }?.let { (words, count, wpm) ->
                    HorizontalDivider(color = Divider)
                    Text(
                        if (wpm > 0L) "$words words \u00B7 $count dictations \u00B7 ~$wpm WPM" else "$words words \u00B7 $count dictations",
                        color = Muted,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
        }
        item {
            GlassPanel {
                Eyebrow("GET STARTED")
                if (ready == 3 && !showPermissions) {
                    SettingsLink(Icons.Default.CheckCircle, "All permissions ready", "Tap to review what you allowed.") { showPermissions = true }
                }
                if (ready != 3 || showPermissions) steps.forEachIndexed { i, (title, granted, action) ->
                    Row(Modifier.fillMaxWidth().heightIn(min = 45.dp), verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text(title, color = Mist, fontWeight = FontWeight.Medium)
                            Text(listOf("Record when you start", "Reach the mic from another app", "Insert in the field you chose")[i],
                                color = Muted, style = MaterialTheme.typography.bodySmall)
                        }
                        if (granted) Icon(Icons.Default.Check, "$title ready", tint = Pine)
                        else TextButton(onClick = action) { Text("Enable") }
                    }
                    if (i != steps.lastIndex) HorizontalDivider(color = Divider)
                }
            }
        }
        item {
            GlassPanel {
                SettingsLink(
                    Icons.Default.Key,
                    if (hasKey) "Gemini API key connected" else "Add your free Gemini API key",
                    if (hasKey) "Tap to update or remove your Google AI Studio key." else "Required for cloud Dictate, Translate, Interpret & Ask — free from Google AI Studio.",
                    onApiKey,
                )
                HorizontalDivider(color = Divider)
                SettingsLink(Icons.AutoMirrored.Filled.HelpOutline, "How to dictate", "A quick guide to the floating mic.", onHelp)
                HorizontalDivider(color = Divider)
                SettingsLink(Icons.Default.CloudOff, "Use without internet", "Set up optional English dictation.", onOffline)
            }
        }
    }
}

@Composable
private fun SettingsLink(icon: ImageVector, title: String, detail: String, onClick: () -> Unit) {
    Row(Modifier.fillMaxWidth().heightIn(min = 62.dp).clip(RoundedCornerShape(12.dp))
        .clickable(role = Role.Button, onClick = onClick).padding(horizontal = 4.dp, vertical = 7.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Box(Modifier.size(34.dp).background(Foam, RoundedCornerShape(11.dp)), contentAlignment = Alignment.Center) {
            Icon(icon, null, tint = Pine, modifier = Modifier.size(19.dp))
        }
        Column(Modifier.weight(1f)) {
            Text(title, color = Ink, fontWeight = FontWeight.SemiBold)
            Text(detail, color = Muted, style = MaterialTheme.typography.bodySmall)
        }
        Icon(Icons.Default.ChevronRight, null, tint = Muted, modifier = Modifier.size(20.dp))
    }
}

@Composable
private fun SettingsIndex(buildName: String, hasKey: Boolean, open: (Int) -> Unit) {
    val context = androidx.compose.ui.platform.LocalContext.current
    val dev = BuildConfig.PRIVATE_BETA_TOOLS || context.applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE != 0
    LazyColumn(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(12.dp),
        contentPadding = PaddingValues(top = 3.dp, bottom = 18.dp)) {
        item { ScreenIntro("MAKE IT YOURS", "Settings", "Choose what you want to change.") }
        item {
            GlassPanel {
                Eyebrow("CLOUD API KEY")
                SettingsLink(
                    Icons.Default.Key,
                    "Gemini API key (BYO)",
                    if (hasKey) "Saved on this device · tap to view setup or change key." else "Bring your own free key from Google AI Studio (step-by-step guide inside).",
                ) { open(13) }
            }
        }
        item {
            GlassPanel {
                Eyebrow("DICTATION")
                SettingsLink(Icons.Default.RecordVoiceOver, "Voice modes", "Choose which modes appear and the translation language.") { open(12) }
                HorizontalDivider(color = Divider)
                SettingsLink(Icons.Default.Translate, "Writing Styles", "Choose how messages and emails should sound.") { open(7) }
                HorizontalDivider(color = Divider)
                SettingsLink(Icons.Default.Mic, "Floating mic", "Choose when it appears and how undo works.") { open(9) }
                HorizontalDivider(color = Divider)
                SettingsLink(Icons.Default.CloudOff, "Offline dictation", "Use English without sending audio online.") { open(8) }
            }
        }
        item {
            GlassPanel {
                Eyebrow("SUPPORT")
                SettingsLink(Icons.AutoMirrored.Filled.HelpOutline, "Help & privacy", "Learn what the mic does and where audio goes.") { open(11) }
            }
        }
        item { Text(if (buildName.isBlank()) "FxckFlow" else "FxckFlow \u00B7 v$buildName" + if (dev) " (dev)" else "", color = Muted,
            modifier = Modifier.padding(start = 4.dp), style = MaterialTheme.typography.bodySmall) }
        if (dev) item { TextButton(onClick = { open(4) }) { Text("Developer tools", color = Muted) } }
    }
}

@Composable
private fun GettingStartedScreen(onHome: () -> Unit) {
    LazyColumn(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(12.dp),
        contentPadding = PaddingValues(top = 3.dp, bottom = 18.dp)) {
        item { ScreenIntro("FIRST DICTATION", "How to dictate", "Try it in Notes before your next message.") }
        item {
            GlassPanel {
                ModeLine(Icons.Default.LooksOne, "Turn on the floating mic", "On Home, grant the three permissions, then tap Turn on bubble.")
                HorizontalDivider(color = Divider)
                ModeLine(Icons.Default.LooksTwo, "Open a text field", "Open Notes or another app. Tap where you want the words to appear.")
                HorizontalDivider(color = Divider)
                ModeLine(Icons.Default.Looks3, "Tap, talk, tap again", "Tap the mic to start. Tap it again to stop and insert your words. You decide when to send.")
            }
        }
        item {
            GlassPanel {
                Eyebrow("MIC CONTROLS")
                Text("Hold the mic to switch modes or snooze for 10 minutes. Drag it down to dismiss it.", color = Ink)
                Text("Online modes send audio for processing. Offline English keeps audio on your device.", color = Muted)
            }
        }
        item {
            GlassPanel {
                Eyebrow("VOICE COMMANDS")
                Text("Say these naturally while dictating (bypassed in Raw style):", color = Ink)
                Text("Formatting: \"new line\", \"new paragraph\", \"bullet point\"", color = Muted, style = MaterialTheme.typography.bodySmall)
                Text("Punctuation: \"question mark\", \"exclamation mark\", \"semicolon\", \"open/close quote\", \"open/close paren\"", color = Muted, style = MaterialTheme.typography.bodySmall)
                Text("Edits: \"scratch that\" (removes last clause), \"delete last word\" \u00B7 Filler words (\"um\", \"uh\") are cleaned automatically.", color = Muted, style = MaterialTheme.typography.bodySmall)
            }
        }
        item { Button(onClick = onHome, modifier = Modifier.fillMaxWidth()) { Text("Go to Home") } }
    }
}

@Composable
private fun VoiceModeSettings(cfg: FxckFlowSettings, onSave: (FxckFlowSettings) -> Unit) {
    var languagesOpen by remember { mutableStateOf(false) }
    LazyColumn(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(12.dp),
        contentPadding = PaddingValues(bottom = 18.dp)) {
        item { ScreenIntro("DICTATION", "Voice modes", "Hold the floating mic to switch modes. FxckFlow chooses the model for you.") }
        item {
            GlassPanel {
                Text("Dictate", color = Ink, fontWeight = FontWeight.SemiBold)
                Text("Turn your speech into text in the original language.", color = Muted)
                HorizontalDivider(color = Divider)
                PreferenceToggle("Translate", "Translate speech into text you can review.", cfg.enableTranslateText) { onSave(cfg.copy(enableTranslateText = it)) }
                HorizontalDivider(color = Divider)
                PreferenceToggle("Interpret", "Hear a spoken translation.", cfg.enableLiveInterpreter) { onSave(cfg.copy(enableLiveInterpreter = it)) }
                HorizontalDivider(color = Divider)
                PreferenceToggle("Ask", "Ask a question and hear the answer.", cfg.enableAskMode) { onSave(cfg.copy(enableAskMode = it)) }
            }
        }
        item {
            GlassPanel {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Text("Translate to", color = Ink, modifier = Modifier.weight(1f))
                    Box {
                        TextButton(onClick = { languagesOpen = true }) { Text(cfg.targetLanguage) }
                        DropdownMenu(expanded = languagesOpen, onDismissRequest = { languagesOpen = false }) {
                            listOf("English","Hindi","Spanish","French","German","Japanese").forEach { language ->
                                DropdownMenuItem(text = { Text(language) }, onClick = {
                                    languagesOpen = false
                                    onSave(cfg.copy(targetLanguage = language))
                                })
                            }
                        }
                    }
                }
                Text("Used by Translate and Interpret. Dictate doesn’t translate your words.", color = Muted,
                    style = MaterialTheme.typography.bodySmall)
            }
        }
    }
}

@Composable
private fun WritingSettings() {
    val scope = rememberCoroutineScope()
    var tick by remember { mutableIntStateOf(0) }
    val styles by produceState<Map<String, String>?>(null, tick) {
        value = withContext(Dispatchers.IO) {
            runCatching {
                val arr = JSONArray(FxckFlowNativeBridge.nativeListStylePreferences())
                (0 until arr.length()).associate {
                    val row = arr.getJSONObject(it)
                    row.optString("category") to row.optString("writing_style")
                }
            }.getOrDefault(emptyMap())
        }
    }
    LazyColumn(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(12.dp), contentPadding = PaddingValues(bottom = 18.dp)) {
        item { ScreenIntro("PERSONALIZATION", "Writing Styles", "Pick a tone for each kind of app.") }
        item {
            WritingStyleDeck(styles) { category, chosen ->
                scope.launch {
                    withContext(Dispatchers.IO) { FxckFlowNativeBridge.nativeSetStylePreference(JSONObject.quote(category), JSONObject.quote(chosen)) }
                    tick++
                }
            }
        }
    }
}

@Composable
private fun BubbleSettings(cfg: FxckFlowSettings, onSave: (FxckFlowSettings) -> Unit) {
    LazyColumn(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(12.dp), contentPadding = PaddingValues(bottom = 18.dp)) {
        item { ScreenIntro("DICTATION", "Floating mic", "Choose what happens while you type.") }
        item {
            GlassPanel {
                PreferenceToggle("Hide outside text fields", "Show the mic only when you can type.", cfg.autoHideBubble) { onSave(cfg.copy(autoHideBubble = it)) }
                HorizontalDivider(color = Divider)
                PreferenceToggle("Shake to undo", "Undo your last dictation in the same field.", cfg.enableShakeToUndo) { onSave(cfg.copy(enableShakeToUndo = it)) }
            }
        }
        item { GlassPanel { Text("Hold the mic to snooze it for 10 minutes. Drag down to dismiss it.", color = Muted) } }
    }
}

@Composable
private fun OfflineSettings(cfg: FxckFlowSettings, onSave: (FxckFlowSettings) -> Unit) {
    val localContext = androidx.compose.ui.platform.LocalContext.current
    val downloadScope = rememberCoroutineScope()
    val latestCfg by androidx.compose.runtime.rememberUpdatedState(cfg)
    var installed by remember { mutableStateOf(false) }
    var offlineAvailable by remember { mutableStateOf<Boolean?>(null) }
    LaunchedEffect(localContext) {
        val state = withContext(Dispatchers.IO) { WhisperOffline.available to WhisperOffline.installed(localContext) }
        offlineAvailable = state.first
        installed = state.second
    }
    var progress by remember { mutableIntStateOf(-1) }
    var localMessage by remember { mutableStateOf("") }
    LazyColumn(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(12.dp), contentPadding = PaddingValues(bottom = 18.dp)) {
        item { ScreenIntro("ON THIS DEVICE", "Offline dictation", "Dictate in English without an internet connection.") }
        item {
            GlassPanel {
                Eyebrow("OFFLINE")
                Text("Local English", color = Mist, style = MaterialTheme.typography.titleMedium)
                Text("Optional 60 MB model. Local dictation never sends audio to the cloud.", color = Muted)
                if (offlineAvailable == null) {
                    Text("Checking device support…", color = Muted)
                } else if (offlineAvailable == false) {
                    Text("Unavailable on this device.", color = Muted)
                } else if (installed) {
                    PreferenceToggle("Show Local in the bubble", "Press and hold the bubble to switch modes.", cfg.enableLocalDictation) {
                        onSave(cfg.copy(enableLocalDictation = it,
                            activeMode = if (!it && cfg.activeMode == "local_dictation") "dictate" else cfg.activeMode))
                    }
                    TextButton(onClick = {
                        if (WhisperOffline.remove(localContext)) {
                            installed = false
                            onSave(cfg.copy(enableLocalDictation = false,
                                activeMode = if (cfg.activeMode == "local_dictation") "dictate" else cfg.activeMode))
                        } else localMessage = "Couldn't remove the model."
                    }) { Text("Remove English model") }
                } else if (progress >= 0) {
                    LinearProgressIndicator(progress = { progress / 100f }, modifier = Modifier.fillMaxWidth())
                    Text("Downloading English model: $progress%", color = Muted)
                } else {
                    OutlinedButton(onClick = {
                        localMessage = ""
                        progress = 0
                        downloadScope.launch {
                            try {
                                withContext(Dispatchers.IO) {
                                    WhisperOffline.install(localContext) { percentage -> progress = percentage }
                                }
                                installed = true
                                onSave(latestCfg.copy(enableLocalDictation = true))
                            } catch (e: kotlinx.coroutines.CancellationException) {
                                throw e
                            } catch (e: Exception) {
                                localMessage = "Couldn't download or verify the model. Try again on a reliable connection."
                            } finally {
                                progress = -1
                            }
                        }
                    }) { Text("Download English model") }
                }
                if (localMessage.isNotEmpty()) Text(localMessage, color = Muted)
            }
        }
        item { GlassPanel { Text("After setup, hold the floating mic and choose Local. Your audio stays on this device.", color = Muted) } }
    }
}
@Composable
private fun PreferenceToggle(title: String, detail: String, checked: Boolean, change: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().heightIn(min = 58.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(end = 10.dp)) {
            Text(title, color = Mist, fontWeight = FontWeight.Medium)
            Text(detail, color = Muted, style = MaterialTheme.typography.bodySmall)
        }
        Switch(checked, change)
    }
}
private val styleCategories = listOf(
    Triple("personal", "Personal", "Conversations and personal messages"),
    Triple("work", "Work", "Team messages and work apps"),
    Triple("email", "Email", "Email and replies"),
    Triple("other", "Other", "Everywhere else"),
)
private val styleOptions = linkedMapOf(
    "natural" to "Natural", "casual" to "Casual", "formal" to "Formal",
    "very_formal" to "Very formal", "raw" to "Verbatim",
)
private val styleDetails = mapOf(
    "natural" to ("Clear and conversational" to "I moved our review to Thursday. Does 2 pm still work?"),
    "casual" to ("Relaxed and direct" to "Hey, moved our review to Thursday. Does 2 still work?"),
    "formal" to ("Polished, with complete sentences" to "I’ve rescheduled our review for Thursday. Please confirm whether 2 pm works for you."),
    "very_formal" to ("More structured, with polite phrasing" to "Our review has been rescheduled for Thursday. Please let me know whether 2 pm is convenient."),
    "raw" to ("Keep the spoken wording" to "I moved our review to Thursday, uh, does two still work for you?"),
)

@Composable
private fun WritingStyleDeck(styles: Map<String, String>?, update: (String, String) -> Unit) {
    var category by rememberSaveable { mutableIntStateOf(0) }
    var expanded by remember { mutableStateOf(false) }
    val selected = styleCategories[category]
    val key = styles?.get(selected.first) ?: "natural"
    val detail = styleDetails[key] ?: styleDetails.getValue("natural")
    GlassPanel {
        Eyebrow("WRITING STYLES")
        Text("Sound like yourself", color = Ink, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
        Row(Modifier.fillMaxWidth().background(CanvasTone, RoundedCornerShape(13.dp)).padding(3.dp)) {
            styleCategories.forEachIndexed { index, (_, label, _) ->
                val active = index == category
                Box(Modifier.weight(1f).heightIn(min = 42.dp).clip(RoundedCornerShape(10.dp))
                    .background(if (active) Foam else Color.Transparent)
                    .selectable(active, role = Role.Tab, onClick = { category = index; expanded = false }),
                    contentAlignment = Alignment.Center) {
                    Text(label, color = if (active) Pine else Muted, style = MaterialTheme.typography.labelMedium,
                        fontWeight = if (active) FontWeight.Bold else FontWeight.Medium, maxLines = 1)
                }
            }
        }
        Text(selected.third, color = Muted, style = MaterialTheme.typography.bodySmall)
        if (styles == null) {
            LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
        } else if (styles.isEmpty()) {
            Text("Writing styles are unavailable right now.", color = Muted)
        } else {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text("Tone", color = Ink, modifier = Modifier.weight(1f))
                Box {
                    TextButton(onClick = { expanded = true }) {
                        Text(styleOptions[key] ?: "Natural")
                        Icon(Icons.Default.KeyboardArrowDown, null, Modifier.size(17.dp))
                    }
                    DropdownMenu(expanded, onDismissRequest = { expanded = false }) {
                        styleOptions.forEach { (id, label) ->
                            DropdownMenuItem(text = { Text(label) }, onClick = { expanded = false; update(selected.first, id) })
                        }
                    }
                }
            }
            Column(Modifier.fillMaxWidth().background(Foam, RoundedCornerShape(14.dp)).padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text("STYLE EXAMPLE", color = Pine, style = MaterialTheme.typography.labelSmall, fontWeight = FontWeight.Bold)
                Text(detail.second, color = Ink, style = MaterialTheme.typography.bodyMedium)
            }
            Text(detail.first + ". Applies in supported writing modes.", color = Muted, style = MaterialTheme.typography.bodySmall)
        }
    }
}

@Composable
private fun GeminiApiKeyScreen(
    onKeyChanged: () -> Unit,
    onOpenOffline: () -> Unit,
) {
    val context = androidx.compose.ui.platform.LocalContext.current
    var inputKey by remember { mutableStateOf(SessionCredentialHolder.currentUserKey(context)) }
    var revealKey by remember { mutableStateOf(false) }
    var savedBanner by remember { mutableStateOf<String?>(null) }
    val saved = SessionCredentialHolder.currentUserKey(context).isNotBlank()

    LazyColumn(
        Modifier.fillMaxSize(),
        verticalArrangement = Arrangement.spacedBy(12.dp),
        contentPadding = PaddingValues(top = 3.dp, bottom = 20.dp),
    ) {
        item {
            ScreenIntro(
                "BRING YOUR OWN KEY",
                "Gemini API key",
                "FxckFlow uses your own free Google AI Studio key for cloud Dictate, Translate, Interpret, and Ask.",
            )
        }
        item {
            GlassPanel(accent = true) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Box(
                        Modifier.size(8.dp).background(
                            if (saved) Pine else Color(0xFF975309),
                            CircleShape,
                        ),
                    )
                    Text(
                        if (saved) "Key saved on this device" else "No Gemini API key saved yet",
                        color = Ink,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
                OutlinedTextField(
                    value = inputKey,
                    onValueChange = {
                        inputKey = it
                        savedBanner = null
                    },
                    label = { Text("Paste your Gemini API key (AIza...)") },
                    singleLine = true,
                    visualTransformation = if (revealKey) VisualTransformation.None else PasswordVisualTransformation(),
                    trailingIcon = {
                        TextButton(onClick = { revealKey = !revealKey }) {
                            Text(if (revealKey) "Hide" else "Show")
                        }
                    },
                    modifier = Modifier.fillMaxWidth(),
                )
                Row(
                    Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Button(
                        onClick = {
                            val trimmed = inputKey.trim()
                            if (trimmed.length < 20 || trimmed.any { it.isWhitespace() }) {
                                savedBanner = "That doesn't look like a valid Gemini API key. Copy the full key from Google AI Studio."
                            } else {
                                SessionCredentialHolder.saveUserKey(context, trimmed)
                                inputKey = trimmed
                                savedBanner = "Gemini API key saved on this device."
                                onKeyChanged()
                            }
                        },
                        modifier = Modifier.weight(1f),
                        colors = ButtonDefaults.buttonColors(containerColor = Pine, contentColor = Color.White),
                    ) {
                        Text("Save key")
                    }
                    if (saved) {
                        OutlinedButton(
                            onClick = {
                                SessionCredentialHolder.clearUserKey(context)
                                inputKey = ""
                                savedBanner = "Gemini API key removed from this device."
                                onKeyChanged()
                            },
                        ) {
                            Text("Remove")
                        }
                    }
                }
                savedBanner?.let { msg ->
                    Text(msg, color = Pine, style = MaterialTheme.typography.bodySmall)
                }
            }
        }
        item {
            GlassPanel {
                Eyebrow("HOW TO GET A FREE KEY (2 MINUTES)")
                ModeLine(
                    Icons.Default.LooksOne,
                    "Open Google AI Studio",
                    "Tap the button below to open aistudio.google.com/apikey in your browser.",
                )
                HorizontalDivider(color = Divider)
                ModeLine(
                    Icons.Default.LooksTwo,
                    "Sign in with Google",
                    "Use your regular Google account. No credit card is required for the free tier.",
                )
                HorizontalDivider(color = Divider)
                ModeLine(
                    Icons.Default.Looks3,
                    "Create & copy your API key",
                    "Tap \"Create API key\", select or create a project, then copy the key (starts with AIza...).",
                )
                HorizontalDivider(color = Divider)
                ModeLine(
                    Icons.Default.Key,
                    "Paste & save in FxckFlow",
                    "Come back here, paste the key into the box above, and tap Save key. You're ready to dictate.",
                )
                Spacer(Modifier.height(4.dp))
                Button(
                    onClick = {
                        runCatching {
                            context.startActivity(
                                Intent(Intent.ACTION_VIEW, Uri.parse("https://aistudio.google.com/apikey")),
                            )
                        }
                    },
                    modifier = Modifier.fillMaxWidth(),
                    colors = ButtonDefaults.buttonColors(containerColor = Pine, contentColor = Color.White),
                ) {
                    Text("Open Google AI Studio")
                }
            }
        }
        item {
            GlassPanel {
                Eyebrow("PRIVACY & OFFLINE OPTION")
                Text(
                    "Your API key is stored only in app-private storage on this device (Android cloud backup is disabled) and is sent only over encrypted HTTPS/WSS directly to Google's Gemini API.",
                    color = Muted,
                    style = MaterialTheme.typography.bodySmall,
                )
                TextButton(onClick = onOpenOffline) {
                    Text("Prefer 100% offline English dictation? Set up whisper.cpp")
                }
            }
        }
    }
}
