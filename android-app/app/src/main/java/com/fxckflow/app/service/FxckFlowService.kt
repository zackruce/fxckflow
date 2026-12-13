package com.fxckflow.app.service

import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.os.SystemClock
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.PixelFormat
import android.graphics.drawable.GradientDrawable
import android.widget.TextView
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.AudioTrack
import android.media.MediaRecorder
import android.os.IBinder
import android.os.VibrationEffect
import android.os.VibratorManager
import android.provider.Settings
import android.util.Base64
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material.icons.filled.Stop
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.setViewTreeLifecycleOwner
import androidx.savedstate.SavedStateRegistry
import androidx.savedstate.SavedStateRegistryController
import androidx.savedstate.SavedStateRegistryOwner
import androidx.savedstate.setViewTreeSavedStateRegistryOwner
import com.fxckflow.app.FxckFlowSettings
import com.fxckflow.app.R
import com.fxckflow.app.local.WhisperOffline
import com.fxckflow.app.SessionCredentialHolder
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import kotlinx.coroutines.flow.asStateFlow
import com.fxckflow.app.SettingsStore
import com.fxckflow.rust.FxckFlowNativeBridge
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import kotlin.math.roundToInt
import kotlin.math.sqrt

enum class BubblePhase { Idle, Listening, Processing, Done, Error }

/**
 * FxckFlow overlay foreground service:
 * - Primary tap action is always Dictate (starting mic only on explicit user gesture)
 * - Long-press opens modes and hide controls without starting the microphone
 * - Focus-identity snapshot prevents cross-field text injection if focus moves mid-dictation
 * - Generation fencing prevents cancelled or older sessions from mutating UI/editor
 * - Translate / Ask preview outputs with explicit Copy / Insert buttons
 */
class FxckFlowService : Service(), LifecycleOwner, SavedStateRegistryOwner, SensorEventListener {

    private val lifecycleRegistry = LifecycleRegistry(this)
    private val savedStateController = SavedStateRegistryController.create(this)
    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    private var windowManager: WindowManager? = null
    private var overlayView: ComposeView? = null
    private var bubbleBaseOffsetPx = 180
    private var bubbleEndOffsetPx: Int? = null
    private var closeTarget: TextView? = null
    private var bubbleDragging = false
    private var closeArmed = false
    private var dragStartX = 0f
    private var dragStartY = 0f
    private var dragTotalX = 0f
    private var dragTotalY = 0f
    private var dragInitialEnd = 0
    private var dragInitialBottom = 0
    private var keyboardTopPx: Int? = null
    private var sensorManager: SensorManager? = null
    private var undoSensorActive = false
    private var snoozeUntilElapsed = 0L
    private var snoozeJob: Job? = null
    private var outputTrack: AudioTrack? = null

    private val phase = MutableStateFlow(BubblePhase.Idle)
    private val level = MutableStateFlow(0f)
    private val statusLabel = MutableStateFlow("FxckFlow")
    private val previewText = MutableStateFlow("")
    private val lastResultText = MutableStateFlow("")
    private val activeMode = MutableStateFlow("dictate")
    private val modePickerOpen = MutableStateFlow(false)
    private val bubbleVisible = MutableStateFlow(true)
    private val copyFallbackHint = MutableStateFlow(false)

    private var recordingJob: Job? = null
    private var eventPollJob: Job? = null
    private var resetBannerJob: Job? = null
    private var currentGeneration: Long = -1L
    private var startFocusJson: String? = null
    private var pcmBuffer = ByteArrayOutputStream()
    private var recordStartedAtMs: Long = 0L
    private var activeStreamingMode = false
    private var captureSettings = FxckFlowSettings()
    private var lastShakeAtMs = 0L

    override val lifecycle: Lifecycle get() = lifecycleRegistry
    override val savedStateRegistry: SavedStateRegistry get() = savedStateController.savedStateRegistry

    override fun onCreate() {
        super.onCreate()
        SessionCredentialHolder.loadBundledTestKey(this)
        savedStateController.performRestore(null)
        lifecycleRegistry.handleLifecycleEvent(Lifecycle.Event.ON_CREATE)
        FxckFlowNativeBridge.nativeInitStorage(getDatabasePath("fxckflow.db").absolutePath)
        activeMode.value = SettingsStore.load(this).activeMode
        sensorManager = getSystemService(SENSOR_SERVICE) as? SensorManager
        val remaining = (bubblePrefs().getLong("until_wall_ms", 0L) - System.currentTimeMillis()).coerceIn(0, SNOOZE_MS)
        if (remaining > 0L) snoozeUntilElapsed = SystemClock.elapsedRealtime() + remaining
        bubbleSnoozed.value = remaining > 0
        ensureChannel()
        startForeground(
            NOTIF_ID,
            buildNotification(if (bubbleSnoozed.value) "Bubble snoozed" else "FxckFlow ready for voice dictation"),
            ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE or ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE,
        )
        serviceRunning.value = true
        FxckFlowAccessibilityService.instance?.refreshFocusForBubble()
        lifecycleRegistry.handleLifecycleEvent(Lifecycle.Event.ON_START)
        lifecycleRegistry.handleLifecycleEvent(Lifecycle.Event.ON_RESUME)
        if (bubbleSnoozed.value) scheduleBubbleResume() else attachOverlayIfPermitted()
        observeFocusChanges()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        activeMode.value = SettingsStore.load(this).activeMode
        if (intent?.action == ACTION_RESUME_BUBBLE && bubbleSnoozed.value) resumeBubble()
        else if (!bubbleSnoozed.value) attachOverlayIfPermitted()
        return START_STICKY
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onDestroy() {
        serviceRunning.value = false
        bubbleSnoozed.value = false
        snoozeJob?.cancel()
        if (captureSettings.activeMode == "local_dictation") WhisperOffline.cancel()
        sensorManager?.unregisterListener(this)
        removeCloseTarget()
        recordingJob?.cancel()
        eventPollJob?.cancel()
        resetBannerJob?.cancel()
        FxckFlowNativeBridge.nativeCancelStreaming()
        outputTrack?.release()
        outputTrack = null
        overlayView?.let { runCatching { windowManager?.removeView(it) } }
        overlayView = null
        lifecycleRegistry.handleLifecycleEvent(Lifecycle.Event.ON_PAUSE)
        lifecycleRegistry.handleLifecycleEvent(Lifecycle.Event.ON_STOP)
        lifecycleRegistry.handleLifecycleEvent(Lifecycle.Event.ON_DESTROY)
        serviceScope.cancel()
        super.onDestroy()
    }

    override fun onSensorChanged(event: SensorEvent?) {
        if (event?.sensor?.type != Sensor.TYPE_ACCELEROMETER) return
        val settings = SettingsStore.load(this)
        if (!settings.enableShakeToUndo || phase.value != BubblePhase.Done || bubbleSnoozed.value) return

        val gX = event.values[0] / SensorManager.GRAVITY_EARTH
        val gY = event.values[1] / SensorManager.GRAVITY_EARTH
        val gZ = event.values[2] / SensorManager.GRAVITY_EARTH
        val gForce = sqrt(gX * gX + gY * gY + gZ * gZ)
        val now = System.currentTimeMillis()
        if (gForce > 2.4f && now - lastShakeAtMs > 1500L) {
            lastShakeAtMs = now
            val undone = FxckFlowAccessibilityService.instance?.undoLastInjection() == true
            if (undone) {
                hapticTap()
                statusLabel.value = "Undone"
                scheduleIdleReset(1400L)
            }
        }
    }

    override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) = Unit

    private fun observeFocusChanges() {
        serviceScope.launch {
            FxckFlowAccessibilityService.focusObservation.collect { obs ->
                keyboardTopPx = obs.keyboardTopPx
                if (bubbleSnoozed.value || bubbleDragging) return@collect
                val view = overlayView
                val params = view?.layoutParams as? WindowManager.LayoutParams
                if (view != null && params != null) updateBubblePosition(view, params)
                copyFallbackHint.value = obs.showCopyFallback
                val settings = SettingsStore.load(this@FxckFlowService)
                val shouldShow = !settings.autoHideBubble ||
                    obs.shouldShowBubble ||
                    phase.value != BubblePhase.Idle ||
                    previewText.value.isNotBlank() ||
                    modePickerOpen.value ||
                    FxckFlowAccessibilityService.instance == null
                bubbleVisible.value = shouldShow
                overlayView?.visibility = if (shouldShow) View.VISIBLE else View.GONE
            }
        }
    }

    private fun updateBubblePosition(view: ComposeView, params: WindowManager.LayoutParams) {
        val wm = windowManager ?: return
        val bounds = wm.currentWindowMetrics.bounds
        val gap = (16 * resources.displayMetrics.density).roundToInt()
        val keyboardOffset = keyboardTopPx?.let { (bounds.bottom - it + gap).coerceIn(0, bounds.height() * 2 / 3) } ?: 0
        val y = maxOf(if (bubbleDragging) 0 else keyboardOffset, bubbleBaseOffsetPx.coerceIn(0, bounds.height() * 2 / 3))
        val width = maxOf(view.width, (48 * resources.displayMetrics.density).roundToInt())
        val maxX = (bounds.width() - width).coerceAtLeast(0)
        val x = (bubbleEndOffsetPx ?: gap).coerceIn(0, maxX)
        if (params.y != y || params.x != x) {
            params.x = x
            params.y = y
            runCatching { wm.updateViewLayout(view, params) }
        }
    }

    private fun bubblePrefs() = getSharedPreferences("fxckflow_bubble_controls", MODE_PRIVATE)

    private fun snoozeBubble() {
        modePickerOpen.value = false
        previewText.value = ""
        lastResultText.value = ""
        resetBannerJob?.cancel()
        setUndoSensor(false)
        phase.value = BubblePhase.Idle
        statusLabel.value = modeDisplayName(activeMode.value)
        snoozeUntilElapsed = SystemClock.elapsedRealtime() + SNOOZE_MS
        bubblePrefs().edit().putLong("until_wall_ms", System.currentTimeMillis() + SNOOZE_MS).apply()
        bubbleSnoozed.value = true
        overlayView?.let { view ->
            runCatching { windowManager?.removeViewImmediate(view) }
            view.disposeComposition()
        }
        overlayView = null
        getSystemService(NotificationManager::class.java).notify(NOTIF_ID, buildNotification("Bubble snoozed for 10 minutes"))
        scheduleBubbleResume()
    }

    private fun scheduleBubbleResume() {
        snoozeJob?.cancel()
        snoozeJob = serviceScope.launch {
            delay((snoozeUntilElapsed - SystemClock.elapsedRealtime()).coerceAtLeast(0L))
            snoozeJob = null
            resumeBubble()
        }
    }

    private fun resumeBubble() {
        snoozeJob?.cancel()
        snoozeJob = null
        snoozeUntilElapsed = 0
        bubblePrefs().edit().remove("until_wall_ms").apply()
        bubbleSnoozed.value = false
        FxckFlowAccessibilityService.instance?.refreshFocusForBubble()
        val obs = FxckFlowAccessibilityService.focusObservation.value
        keyboardTopPx = obs.keyboardTopPx
        bubbleVisible.value = !SettingsStore.load(this).autoHideBubble || obs.shouldShowBubble ||
            FxckFlowAccessibilityService.instance == null
        attachOverlayIfPermitted()
        overlayView?.visibility = if (bubbleVisible.value) View.VISIBLE else View.GONE
        getSystemService(NotificationManager::class.java).notify(NOTIF_ID, buildNotification("FxckFlow ready for voice dictation"))
    }

    private fun dpPx(dp: Int): Int = (dp * resources.displayMetrics.density).roundToInt()

    private fun styleCloseTarget(view: TextView, armed: Boolean) {
        view.text = "×"
        view.setTextColor(if (armed) 0xFFFFDFE2.toInt() else 0xFFE4F5F3.toInt())
        view.background = GradientDrawable().apply {
            shape = GradientDrawable.OVAL
            setColor(if (armed) 0xEE8A3A50.toInt() else 0xE0213442.toInt())
            setStroke(dpPx( if (armed) 2 else 1), if (armed) 0xFFFFB8C2.toInt() else 0xB997D9D1.toInt())
        }
        view.scaleX = if (armed) 1.13f else 1f
        view.scaleY = view.scaleX
    }

    private fun startBubbleDrag(view: ComposeView, params: WindowManager.LayoutParams) {
        if (bubbleDragging || phase.value == BubblePhase.Listening || phase.value == BubblePhase.Processing) return
        val wm = windowManager ?: return
        val location = IntArray(2)
        view.getLocationOnScreen(location)
        dragStartX = location[0] + view.width - dpPx(24).toFloat()
        dragStartY = location[1] + view.height - dpPx(24).toFloat()
        dragInitialEnd = params.x
        dragInitialBottom = params.y
        dragTotalX = 0f
        dragTotalY = 0f
        closeArmed = false
        bubbleDragging = true
        val target = TextView(this).apply {
            gravity = Gravity.CENTER
            textSize = 32f
            includeFontPadding = false
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
            styleCloseTarget(this, false)
        }
        val size = dpPx(60)
        val targetParams = WindowManager.LayoutParams(size, size,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or
                WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT).apply {
            gravity = Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL
            y = dpPx(20)
            alpha = .8f
            title = "FxckFlow drag target"
        }
        if (runCatching { wm.addView(target, targetParams) }.isSuccess) closeTarget = target
    }

    private fun moveBubbleDrag(view: ComposeView, params: WindowManager.LayoutParams, dx: Float, dy: Float) {
        if (!bubbleDragging) return
        val wm = windowManager ?: return
        dragTotalX += dx
        dragTotalY += dy
        val maxX = (wm.currentWindowMetrics.bounds.width() - view.width).coerceAtLeast(0)
        bubbleEndOffsetPx = (dragInitialEnd - dragTotalX.roundToInt()).coerceIn(0, maxX)
        bubbleBaseOffsetPx = (dragInitialBottom - dragTotalY.roundToInt()).coerceAtLeast(0)
        updateBubblePosition(view, params)
        val target = closeTarget ?: return
        if (target.width == 0) return
        val pos = IntArray(2)
        target.getLocationOnScreen(pos)
        val deltaX = dragStartX + dragTotalX - (pos[0] + target.width / 2f)
        val deltaY = dragStartY + dragTotalY - (pos[1] + target.height / 2f)
        val radius = dpPx(40).toFloat()
        val hit = dragTotalY >= dpPx(32) && deltaX * deltaX + deltaY * deltaY <= radius * radius
        if (hit != closeArmed) {
            closeArmed = hit
            styleCloseTarget(target, hit)
            if (hit) hapticTap()
        }
    }

    private fun removeCloseTarget() {
        closeTarget?.let { target -> runCatching { windowManager?.removeView(target) } }
        closeTarget = null
        closeArmed = false
    }

    private fun endBubbleDrag(view: ComposeView, params: WindowManager.LayoutParams, cancelled: Boolean) {
        if (!bubbleDragging) return
        val dismiss = closeArmed && !cancelled
        bubbleDragging = false
        removeCloseTarget()
        if (dismiss) {
            hapticTap()
            dismissBubble()
        } else {
            if (cancelled) {
                bubbleEndOffsetPx = dragInitialEnd
                bubbleBaseOffsetPx = dragInitialBottom
            }
            updateBubblePosition(view, params)
            FxckFlowAccessibilityService.instance?.refreshFocusForBubble()
        }
    }

    private fun dismissBubble() {
        bubblePrefs().edit().remove("until_wall_ms").apply()
        stopSelf()
    }

    private fun setUndoSensor(enabled: Boolean) {
        if (undoSensorActive == enabled) return
        undoSensorActive = if (enabled) {
            sensorManager?.getDefaultSensor(Sensor.TYPE_ACCELEROMETER)?.let {
                sensorManager?.registerListener(this, it, SensorManager.SENSOR_DELAY_UI)
            } == true
        } else {
            sensorManager?.unregisterListener(this)
            false
        }
    }

    private fun attachOverlayIfPermitted() {
        if (bubbleSnoozed.value || overlayView != null || !Settings.canDrawOverlays(this)) return
        val wm = getSystemService(WINDOW_SERVICE) as WindowManager
        windowManager = wm

        val params = WindowManager.LayoutParams(
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.BOTTOM or Gravity.RIGHT
            x = (16 * resources.displayMetrics.density).roundToInt()
            y = 180
        }

        val view = ComposeView(this).apply {
            setViewTreeLifecycleOwner(this@FxckFlowService)
            setViewTreeSavedStateRegistryOwner(this@FxckFlowService)
            setContent {
                val p by phase.collectAsState()
                val lvl by level.collectAsState()
                val lbl by statusLabel.collectAsState()
                val preview by previewText.collectAsState()
                val mode by activeMode.collectAsState()
                val pickerOpen by modePickerOpen.collectAsState()
                val visible by bubbleVisible.collectAsState()
                val showCopy by copyFallbackHint.collectAsState()
                val lastText by lastResultText.collectAsState()
                val settings = SettingsStore.load(this@FxckFlowService)

                AnimatedVisibility(
                    visible = visible,
                    enter = fadeIn() + scaleIn(initialScale = 0.9f),
                    exit = fadeOut() + scaleOut(targetScale = 0.9f),
                ) {
                    FxckFlowFloatingBubble(
                        phase = p,
                        level = lvl,
                        label = lbl,
                        preview = preview,
                        activeMode = mode,
                        pickerOpen = pickerOpen,
                        settings = settings,
                        copyResult = lastText.takeIf { showCopy }.orEmpty(),
                        onToggle = {
                            modePickerOpen.value = false
                            onBubbleTapped()
                        },
                        onOpenModePicker = {
                            if (p == BubblePhase.Listening) {
                                cancelDictation()
                            } else if (p == BubblePhase.Idle || p == BubblePhase.Done || p == BubblePhase.Error) {
                                hapticTap()
                                modePickerOpen.value = !modePickerOpen.value
                            }
                        },
                        onSelectMode = { chosen ->
                            activeMode.value = chosen
                            SettingsStore.save(this@FxckFlowService, SettingsStore.load(this@FxckFlowService).copy(activeMode = chosen))
                            modePickerOpen.value = false
                            statusLabel.value = modeDisplayName(chosen)
                        },
                        onSnooze = { snoozeBubble() },
                        onCopyText = { txt ->
                            val copied = runCatching {
                                val cm = getSystemService(CLIPBOARD_SERVICE) as android.content.ClipboardManager
                                cm.setPrimaryClip(android.content.ClipData.newPlainText("FxckFlow Dictation", txt))
                            }.isSuccess
                            if (!copied) {
                                statusLabel.value = "Saved to history"
                                return@FxckFlowFloatingBubble
                            }
                            previewText.value = ""
                            statusLabel.value = "Copied"
                            scheduleIdleReset(1400L)
                        },
                        onInsertPreview = { txt ->
                            val outcome = FxckFlowAccessibilityService.instance
                                ?.injectDictatedTextWithGuard(txt, startFocusJson)
                            previewText.value = ""
                            statusLabel.value = if (outcome == InjectOutcome.Injected) "Inserted" else "Copied"
                            scheduleIdleReset(1600L)
                        },
                        onDismissPreview = { previewText.value = "" },
                        onDragStart = { startBubbleDrag(this@apply, params) },
                        onDrag = { dx, dy -> moveBubbleDrag(this@apply, params, dx, dy) },
                        onDragEnd = { cancelled -> endBubbleDrag(this@apply, params, cancelled) },
                    )
                }
            }
        }
        overlayView = view
        wm.addView(view, params)
        view.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ -> updateBubblePosition(view, params) }
        updateBubblePosition(view, params)
    }

    private fun onBubbleTapped() {
        hapticTap()
        when (phase.value) {
            BubblePhase.Idle, BubblePhase.Done, BubblePhase.Error -> startDictation()
            BubblePhase.Listening -> stopAndFinalize()
            BubblePhase.Processing -> Unit
        }
    }

    private fun cancelDictation() {
        if (captureSettings.activeMode == "local_dictation") WhisperOffline.cancel()
        hapticTap()
        recordingJob?.cancel()
        pcmBuffer = ByteArrayOutputStream()
        eventPollJob?.cancel()
        if (activeStreamingMode) {
            FxckFlowNativeBridge.nativeCancelStreaming()
            activeStreamingMode = false
        }
        currentGeneration = -1L
        FxckFlowNativeBridge.nativeForceResetDictation(System.currentTimeMillis())
        level.value = 0f
        phase.value = BubblePhase.Idle
        statusLabel.value = modeDisplayName(activeMode.value)
    }

    @SuppressLint("MissingPermission")
    private fun startDictation() {
        resetBannerJob?.cancel()
        setUndoSensor(false)
        previewText.value = ""
        val settings = SettingsStore.load(this).withFixedCloudRoutes()
        val local = settings.activeMode == "local_dictation"
        if (local && !WhisperOffline.installed(this)) {
            phase.value = BubblePhase.Error
            statusLabel.value = "Local model not installed"
            scheduleIdleReset(2400L)
            return
        }

        if (!local && !settings.useLocalMockAsr && SessionCredentialHolder.keyFor(if (settings.useStreamingAsr) settings.wsUrl else settings.recordedUrl).isBlank()) {
            phase.value = BubblePhase.Error
            statusLabel.value = "Add Gemini API key in Settings"
            scheduleIdleReset(2600L)
            return
        }

        captureSettings = settings
        android.util.Log.i("FxckFlowRoute", "start mode=" + settings.activeMode +
            " engine=" + if (local) "local-whisper" else if (settings.useLocalMockAsr) "local-mock" else settings.effectiveLiveModel())
        startFocusJson = FxckFlowAccessibilityService.instance?.captureFocusIdentityJson()

        val now = System.currentTimeMillis()
        val gen = FxckFlowNativeBridge.nativeBeginDictation(now)
        val assignedGen = if (gen < 0) {
            FxckFlowNativeBridge.nativeForceResetDictation(now)
            FxckFlowNativeBridge.nativeBeginDictation(now)
        } else {
            gen
        }
        currentGeneration = assignedGen
        FxckFlowNativeBridge.nativeResetAudioSession(SAMPLE_RATE_HZ)

        activeStreamingMode = !local && settings.useStreamingAsr
        if (activeStreamingMode) {
            val mockUrl = if (settings.useLocalMockAsr) {
                FxckFlowNativeBridge.nativeStartLocalMockAsr("FxckFlow Gemini Live protocol verified.")
            } else {
                null
            }
            val startRaw = FxckFlowNativeBridge.nativeStartStreaming(
                settings.toStreamingRustJson(overrideWsUrl = mockUrl, generation = assignedGen),
            )
            val startObj = runCatching { JSONObject(startRaw) }.getOrNull()
            if (startObj?.optBoolean("ok", false) != true) {
                if (settings.enableRecordedFallback) {
                    activeStreamingMode = false
                } else {
                    phase.value = BubblePhase.Error
                    statusLabel.value = "Could not connect"
                    scheduleIdleReset(2500L)
                    return
                }
            }
        }

        val minBuf = AudioRecord.getMinBufferSize(
            SAMPLE_RATE_HZ,
            AudioFormat.CHANNEL_IN_MONO,
            AudioFormat.ENCODING_PCM_16BIT,
        ).coerceAtLeast(3200)

        val recorder = AudioRecord(
            MediaRecorder.AudioSource.MIC,
            SAMPLE_RATE_HZ,
            AudioFormat.CHANNEL_IN_MONO,
            AudioFormat.ENCODING_PCM_16BIT,
            minBuf * 2,
        )
        if (recorder.state != AudioRecord.STATE_INITIALIZED) {
            recorder.release()
            if (activeStreamingMode) FxckFlowNativeBridge.nativeCancelStreaming()
            activeStreamingMode = false
            FxckFlowNativeBridge.nativeTransitionDictation(assignedGen, "error", "Mic init failed", System.currentTimeMillis())
            phase.value = BubblePhase.Error
            statusLabel.value = "Mic unavailable"
            scheduleIdleReset(2500L)
            return
        }

        pcmBuffer = ByteArrayOutputStream()
        recordStartedAtMs = System.currentTimeMillis()
        FxckFlowNativeBridge.nativeTransitionDictation(assignedGen, "listening", "", recordStartedAtMs)
        phase.value = BubblePhase.Listening
        statusLabel.value = if (local) "Offline" else if (activeStreamingMode) "Live" else "Recording"

        if (activeStreamingMode) {
            startStreamingEventPoller(assignedGen, settings.activeMode)
        }

        val streamThisCapture = activeStreamingMode
        val bufferThisCapture = pcmBuffer
        recordingJob = serviceScope.launch(Dispatchers.IO) {
            val chunk = ByteArray(1280) // 40ms @ 16kHz 16-bit mono
            var capturedBytes = 0
            try {
                recorder.startRecording()
                while (phase.value == BubblePhase.Listening && currentGeneration == assignedGen) {
                    val n = recorder.read(chunk, 0, chunk.size)
                    if (currentGeneration != assignedGen) break
                    if (n < 0) error("Microphone read failed")
                    if (n == 0) {
                        delay(10L)
                        continue
                    }
                    val available = minOf(n, WhisperOffline.MAX_BYTES - capturedBytes)
                    if (available > 0) {
                        val frame = chunk.copyOf(available)
                        capturedBytes += available
                        if (streamThisCapture) {
                            if (!FxckFlowNativeBridge.nativePushStreamingPcm(frame)) error("Stream closed")
                        } else {
                            synchronized(bufferThisCapture) { bufferThisCapture.write(frame) }
                            level.value = FxckFlowNativeBridge.nativeObserveAudioLevel(frame)
                        }
                    }
                    if (capturedBytes >= WhisperOffline.MAX_BYTES) {
                        serviceScope.launch(Dispatchers.Main) {
                            if (currentGeneration == assignedGen && phase.value == BubblePhase.Listening) stopAndFinalize()
                        }
                        break
                    }
                }
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (_: Exception) {
                serviceScope.launch(Dispatchers.Main) {
                    if (currentGeneration == assignedGen && phase.value == BubblePhase.Listening) {
                        cancelDictation()
                        phase.value = BubblePhase.Error
                        statusLabel.value = if (streamThisCapture) "Recording interrupted" else "Mic unavailable"
                        scheduleIdleReset(2500L)
                    }
                }
            } finally {
                runCatching { recorder.stop() }
                recorder.release()
            }
        }
    }

    private fun startStreamingEventPoller(sessionGen: Long, mode: String) {
        eventPollJob?.cancel()
        eventPollJob = serviceScope.launch(Dispatchers.IO) {
            while (
                (phase.value == BubblePhase.Listening || phase.value == BubblePhase.Processing) &&
                currentGeneration == sessionGen
            ) {
                drainStreamingEvents(sessionGen, mode)
                delay(40L)
            }
        }
    }

    private fun drainStreamingEvents(sessionGen: Long, mode: String) {
        val raw = FxckFlowNativeBridge.nativePollStreamingEvents()
        val arr = runCatching { JSONArray(raw) }.getOrNull() ?: return
        for (i in 0 until arr.length()) {
            val ev = arr.optJSONObject(i) ?: continue
            if (ev.optLong("generation", -1L) != sessionGen || currentGeneration != sessionGen) continue
            when (ev.optString("event")) {
                "audio_level" -> level.value = ev.optDouble("level", 0.0).toFloat()
                "output_audio" -> if (mode == "live_interpreter" || mode == "ask") {
                    runCatching { playPcm24kBase64(ev.optString("pcm_24khz_base64", "")) }
                }
            }
        }
    }

    private fun playPcm24kBase64(b64: String) {
        if (b64.isBlank()) return
        val bytes = runCatching { Base64.decode(b64, Base64.DEFAULT) }.getOrNull() ?: return
        if (outputTrack == null) {
            val minBuf = AudioTrack.getMinBufferSize(
                24_000,
                AudioFormat.CHANNEL_OUT_MONO,
                AudioFormat.ENCODING_PCM_16BIT,
            )
            outputTrack = AudioTrack.Builder()
                .setAudioAttributes(
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_ASSISTANCE_ACCESSIBILITY)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
                        .build(),
                )
                .setAudioFormat(
                    AudioFormat.Builder()
                        .setSampleRate(24_000)
                        .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                        .setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
                        .build(),
                )
                .setBufferSizeInBytes(minBuf.coerceAtLeast(4800))
                .setTransferMode(AudioTrack.MODE_STREAM)
                .build()
                .apply { play() }
        }
        val written = outputTrack?.write(bytes, 0, bytes.size) ?: 0
        if (written > 0) android.util.Log.d("FxckFlowRoute", "Output PCM played")

    }

    private fun stopAndFinalize() {
        val gen = currentGeneration
        val focusAtStart = startFocusJson
        val now = System.currentTimeMillis()
        val durationMs = (now - recordStartedAtMs).coerceAtLeast(0L)
        FxckFlowNativeBridge.nativeTransitionDictation(gen, "processing", "", now)
        phase.value = BubblePhase.Processing
        statusLabel.value = "Polishing"
        level.value = 0f

        val settings = captureSettings
        val useStream = activeStreamingMode
        val submittedBuffer = pcmBuffer
        pcmBuffer = ByteArrayOutputStream()
        activeStreamingMode = false

        serviceScope.launch(Dispatchers.IO) {
            recordingJob?.join()
            if (currentGeneration != gen) return@launch

            val targetPkg = FxckFlowAccessibilityService.instance?.currentPackageName()
            val modeJson = "\"${settings.activeMode}\""
            val outcomeRaw = if (settings.activeMode == "local_dictation") {
                val pcm = synchronized(submittedBuffer) { submittedBuffer.toByteArray().also { submittedBuffer.reset() } }
                val transcript = runCatching { WhisperOffline.decode(this@FxckFlowService, pcm) }.getOrNull()
                if (transcript.isNullOrBlank() || currentGeneration != gen) {
                    JSONObject().put("ok", false).put("error", "No speech recognized offline").toString()
                } else {
                    val stored = runCatching {
                        JSONObject(FxckFlowNativeBridge.nativeProcessAndRecord(transcript, targetPkg, null,
                            durationMs, "whisper_cpp", System.currentTimeMillis()))
                    }.getOrNull()
                    JSONObject().put("ok", true).put("final_text", stored?.optString("final_text", transcript) ?: transcript).toString()
                }
            } else if (useStream) {
                FxckFlowNativeBridge.nativeFinishStreamingAndProcess(
                    asrConfigJson = if (settings.useLocalMockAsr) settings.toRestRustJson("") else settings.toRestRustJson(),
                    modeJson = modeJson,
                    targetLanguage = settings.targetLanguage,
                    packageName = targetPkg,
                    browserHost = null,
                    durationMs = durationMs,
                    nowMs = System.currentTimeMillis(),
                )
            } else {
                val pcm = synchronized(submittedBuffer) { submittedBuffer.toByteArray().also { submittedBuffer.reset() } }
                FxckFlowNativeBridge.nativeTranscribeAndProcess(
                    pcmBytes = pcm,
                    asrConfigJson = if (settings.useLocalMockAsr) settings.toRestRustJson("") else settings.toRestRustJson(),
                    modeJson = modeJson,
                    targetLanguage = settings.targetLanguage,
                    packageName = targetPkg,
                    browserHost = null,
                    durationMs = durationMs,
                    nowMs = System.currentTimeMillis(),
                )
            }

            eventPollJob?.cancelAndJoin()
            if (currentGeneration != gen) return@launch
            if (useStream) drainStreamingEvents(gen, settings.activeMode)

            val outcome = runCatching { JSONObject(outcomeRaw) }.getOrNull()
            val ok = outcome?.optBoolean("ok", false) == true
            val finalText = outcome?.optString("final_text", "").orEmpty()
            val audioOnly = outcome?.optBoolean("audio_only", false) == true
            val translated = outcome?.optString("translated_text", "")?.takeIf { it.isNotBlank() && it != "null" }

            android.util.Log.i("FxckFlowEditor", "Finalize mode="+settings.activeMode+" ok="+ok+" chars="+finalText.length)
            if (ok && (finalText.isNotBlank() || audioOnly)) {
                FxckFlowNativeBridge.nativeTransitionDictation(gen, "idle", "", System.currentTimeMillis())
                serviceScope.launch(Dispatchers.Main) {
                    if (currentGeneration != gen) return@launch
                    hapticTap()

                    when (settings.activeMode) {
                        "translate_text", "ask" -> {
                            val shown = translated ?: finalText
                            lastResultText.value = shown
                            previewText.value = shown
                            phase.value = BubblePhase.Done
                            statusLabel.value = if (audioOnly) "Spoken answer" else "Preview"
                            if (audioOnly) scheduleIdleReset(2600L)
                        }
                        "live_interpreter" -> {
                            lastResultText.value = finalText
                            previewText.value = finalText
                            phase.value = BubblePhase.Done
                            statusLabel.value = "Interpreted"
                            if (audioOnly) scheduleIdleReset(2600L)
                        }
                        else -> {
                            lastResultText.value = finalText
                            val editorService = FxckFlowAccessibilityService.instance
                            if (editorService == null) {
                                // Do not claim clipboard success when Android disconnects accessibility.
                                previewText.value = finalText
                                phase.value = BubblePhase.Done
                                statusLabel.value = "Saved to history"
                                return@launch
                            }
                            val injectResult = editorService.injectDictatedTextWithGuard(finalText, focusAtStart)
                            phase.value = BubblePhase.Done
                            setUndoSensor(injectResult == InjectOutcome.Injected && settings.enableShakeToUndo)
                            statusLabel.value = when (injectResult) {
                                InjectOutcome.Injected -> "Injected"
                                InjectOutcome.BlockedMovedFocus -> "Focus moved • Copied"
                                InjectOutcome.CopiedFallback -> "Copied"
                            }
                            scheduleIdleReset(1800L)
                        }
                    }
                }
            } else {
                val err = outcome?.optString("error", "Transcription failed").orEmpty()
                FxckFlowNativeBridge.nativeTransitionDictation(gen, "error", err, System.currentTimeMillis())
                serviceScope.launch(Dispatchers.Main) {
                    if (currentGeneration != gen) return@launch
                    phase.value = BubblePhase.Error
                    statusLabel.value = when (settings.activeMode) {
                        "translate_text", "live_interpreter" -> "Could not translate"
                        "ask" -> "No answer received"
                        else -> "Could not transcribe"
                    }
                    scheduleIdleReset(2600L)
                }
            }
        }
    }

    private fun scheduleIdleReset(delayMs: Long) {
        resetBannerJob?.cancel()
        resetBannerJob = serviceScope.launch {
            delay(delayMs)
            setUndoSensor(false)
            if (phase.value == BubblePhase.Done || phase.value == BubblePhase.Error) {
                phase.value = BubblePhase.Idle
                statusLabel.value = modeDisplayName(activeMode.value)
            }
        }
    }

    private fun hapticTap() {
        val vm = getSystemService(VIBRATOR_MANAGER_SERVICE) as? VibratorManager ?: return
        vm.defaultVibrator.vibrate(VibrationEffect.createPredefined(VibrationEffect.EFFECT_CLICK))
    }

    private fun ensureChannel() {
        val nm = getSystemService(NOTIFICATION_SERVICE) as NotificationManager
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL_ID, "FxckFlow Dictation", NotificationManager.IMPORTANCE_LOW),
        )
    }

    private fun buildNotification(text: String): Notification {
        val builder = Notification.Builder(this, CHANNEL_ID)
            .setContentTitle("FxckFlow")
            .setContentText(text)
            .setSmallIcon(R.drawable.fxckflow_brand_mark)
            .setOngoing(true)
        if (bubbleSnoozed.value) {
            val show = PendingIntent.getService(this, 1, Intent(this, FxckFlowService::class.java).setAction(ACTION_RESUME_BUBBLE),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
            builder.addAction(Notification.Action.Builder(null, "Show now", show).build())
        }
        return builder.build()
    }

    companion object {
        private val serviceRunning = MutableStateFlow(false)
        val isRunning = serviceRunning.asStateFlow()
        private val bubbleSnoozed = MutableStateFlow(false)
        val isSnoozed = bubbleSnoozed.asStateFlow()
        internal fun wantsFocusUpdates(): Boolean = serviceRunning.value && !bubbleSnoozed.value
        const val ACTION_RESUME_BUBBLE = "com.fxckflow.app.RESUME_BUBBLE"
        private const val SNOOZE_MS = 600_000L
        private const val SAMPLE_RATE_HZ = 16_000
        private const val CHANNEL_ID = "fxckflow_service"
        private const val NOTIF_ID = 1001
    }
}

private fun modeDisplayName(mode: String): String = when (mode) {
    "translate_text" -> "Translate"
    "live_interpreter" -> "Interpreter"
    "ask" -> "Ask"
    "local_dictation" -> "Local"
    else -> "FxckFlow"
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun FxckFlowFloatingBubble(
    phase: BubblePhase,
    level: Float,
    label: String,
    preview: String,
    activeMode: String,
    pickerOpen: Boolean,
    settings: FxckFlowSettings,
    copyResult: String,
    onToggle: () -> Unit,
    onOpenModePicker: () -> Unit,
    onSelectMode: (String) -> Unit,
    onSnooze: () -> Unit,
    onCopyText: (String) -> Unit,
    onInsertPreview: (String) -> Unit,
    onDismissPreview: () -> Unit,
    onDragStart: () -> Unit,
    onDrag: (Float, Float) -> Unit,
    onDragEnd: (Boolean) -> Unit,
) {
    val glassTint by animateColorAsState(
        when (phase) {
            BubblePhase.Idle -> Color(0x412A5263)
            BubblePhase.Listening -> Color(0x60416784)
            BubblePhase.Processing -> Color(0x5B31405D)
            BubblePhase.Done -> Color(0x60378068)
            BubblePhase.Error -> Color(0x91622634)
        },
        label = "bubbleBg",
    )

    Column(
        horizontalAlignment = Alignment.End,
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        val localInstalled = WhisperOffline.installed(androidx.compose.ui.platform.LocalContext.current)
        if (pickerOpen && phase != BubblePhase.Listening) {
            Surface(
                color = Color(0xF2263646),
                shape = RoundedCornerShape(16.dp),
                border = BorderStroke(1.dp, Color(0x33FFFFFF)),
            ) {
                Column(Modifier.width(168.dp).padding(horizontal = 8.dp, vertical = 4.dp)) {
                    Text("Voice mode", color = Color(0xFFBED9E0), fontSize = 11.sp,
                        modifier = Modifier.padding(start = 9.dp, top = 8.dp, bottom = 2.dp))
                    val modes = buildList {
                        add("dictate" to "Dictate")
                        if (settings.enableTranslateText) add("translate_text" to "Translate")
                        if (settings.enableLiveInterpreter) add("live_interpreter" to "Interpret")
                        if (settings.enableAskMode) add("ask" to "Ask")
                        if (settings.enableLocalDictation && localInstalled) add("local_dictation" to "Local")
                    }
                    modes.forEach { (id, title) ->
                        TextButton(onClick = { onSelectMode(id) }, modifier = Modifier.fillMaxWidth()) {
                            Text(title, color = Color.White, modifier = Modifier.weight(1f))
                            if (activeMode == id) Icon(Icons.Default.Check, "Selected",
                                tint = Color(0xFF9AF5D8), modifier = Modifier.size(16.dp))
                        }
                    }
                    if (copyResult.isNotBlank()) {
                        TextButton(onClick = { onCopyText(copyResult); onOpenModePicker() },
                            modifier = Modifier.fillMaxWidth()) { Text("Copy last result", color = Color(0xFFB8DBFF)) }
                    }
                    TextButton(onClick = onSnooze, modifier = Modifier.fillMaxWidth()) {
                        Text("Snooze 10 min", color = Color(0xFFB9EDE7), modifier = Modifier.weight(1f))
                    }
                }
            }
        }

        if (preview.isNotBlank() && !pickerOpen) {
            Surface(
                color = Color(0xF210131C),
                shape = RoundedCornerShape(16.dp),
                border = BorderStroke(1.dp, Color(0x33FFFFFF)),
                modifier = Modifier.widthIn(max = 280.dp),
            ) {
                Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(preview, color = Color.White, fontSize = 13.sp, maxLines = 4, overflow = TextOverflow.Ellipsis)
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        TextButton(onClick = { onCopyText(preview) }) { Text("Copy", color = Color(0xFF93C5FD), fontSize = 12.sp) }
                        TextButton(onClick = { onInsertPreview(preview) }) { Text("Insert", color = Color(0xFF6EE7B7), fontSize = 12.sp) }
                        TextButton(onClick = onDismissPreview) { Text("Close", color = Color(0xFF9CA3AF), fontSize = 12.sp) }
                    }
                }
            }
        }

        if (phase == BubblePhase.Error) {
            Surface(color = Color(0xF32F2029), shape = RoundedCornerShape(12.dp)) {
                Text(label, color = Color.White, fontSize = 12.sp,
                    modifier = Modifier.widthIn(max = 180.dp).padding(horizontal = 10.dp, vertical = 6.dp))
            }
        }

        val tapLabel = when (phase) {
            BubblePhase.Listening -> "Stop recording"
            BubblePhase.Processing -> "Processing dictation"
            else -> "Start dictation"
        }
        val holdLabel = if (phase == BubblePhase.Listening) "Cancel recording" else "Modes and snooze"
        val canDrag = !pickerOpen && preview.isBlank() && phase != BubblePhase.Listening && phase != BubblePhase.Processing
        Surface(
            color = Color.Transparent,
            shape = CircleShape,
            shadowElevation = 3.dp,
            modifier = Modifier.size(48.dp),
        ) {
            Box(
                contentAlignment = Alignment.Center,
                modifier = Modifier.size(48.dp)
                    .pointerInput(canDrag) {
                        if (canDrag) detectDragGestures(
                            onDragStart = { onDragStart() },
                            onDragEnd = { onDragEnd(false) },
                            onDragCancel = { onDragEnd(true) },
                        ) { change, dragAmount ->
                            change.consume()
                            onDrag(dragAmount.x, dragAmount.y)
                        }
                    }
                    .semantics { stateDescription = if (phase == BubblePhase.Idle) modeDisplayName(activeMode) else label }
                    .combinedClickable(
                        enabled = phase != BubblePhase.Processing,
                        role = Role.Button,
                        onClickLabel = tapLabel,
                        onLongClickLabel = holdLabel,
                        onClick = onToggle,
                        onLongClick = onOpenModePicker,
                    ),
            ) {
                Canvas(Modifier.matchParentSize()) {
                    val rim = 1.2.dp.toPx()
                    drawCircle(glassTint)
                    drawCircle(Brush.verticalGradient(
                        0f to Color(0x88E9FFFC), .28f to Color(0x35CBF4F6),
                        .58f to Color.Transparent, 1f to Color(0x57212F53)))
                    val edge = if (phase == BubblePhase.Listening) {
                        Brush.verticalGradient(listOf(Color(0xFFBAFFEA).copy(alpha = .65f + .35f * level.coerceIn(0f,1f)), Color(0xCC5CECCE)))
                    } else Brush.verticalGradient(listOf(Color(0xE8F5FFFF), Color(0x6869879F), Color(0xD192F3D8)))
                    drawCircle(brush = edge, radius = size.minDimension / 2 - rim, style = Stroke(rim))
                    drawArc(
                        color = Color(0xA2FFFFFF), startAngle = 207f, sweepAngle = 100f, useCenter = false,
                        topLeft = Offset(3.4.dp.toPx(), 3.4.dp.toPx()),
                        size = androidx.compose.ui.geometry.Size(size.width - 6.8.dp.toPx(), size.height - 6.8.dp.toPx()),
                        style = Stroke(.8.dp.toPx()),
                    )
                    drawCircle(Color(0x90203241), radius = 15.dp.toPx())
                }
                when (phase) {
                    BubblePhase.Listening -> Icon(Icons.Default.Stop, "Recording", tint = Color(0xFFB8F8E4), modifier = Modifier.size(19.dp))
                    BubblePhase.Processing -> CircularProgressIndicator(color = Color(0xFF9AF5D8), strokeWidth = 2.dp, modifier = Modifier.size(20.dp))
                    BubblePhase.Done -> Icon(Icons.Default.Check, "Done", tint = Color(0xFF6EE7B7), modifier = Modifier.size(21.dp))
                    else -> Icon(painterResource(R.drawable.fxckflow_brand_mark), "FxckFlow", tint = Color(0xFF9AF5D8), modifier = Modifier.size(25.dp))
                }
            }
        }
    }
}
