package com.fxckflow.app.service

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.InputMethod
import android.content.ClipData
import android.content.ClipboardManager
import android.os.Bundle
import android.text.InputType
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityWindowInfo
import android.view.inputmethod.EditorInfo
import com.fxckflow.rust.FxckFlowNativeBridge
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import org.json.JSONArray
import org.json.JSONObject

data class FocusObservation(
    val packageName: String? = null,
    val isSearchField: Boolean = false,
    val shouldShowBubble: Boolean = false,
    val showCopyFallback: Boolean = false,
    val keyboardTopPx: Int? = null,
)

enum class InjectOutcome {
    Injected,
    BlockedMovedFocus,
    CopiedFallback,
}

/**
 * Accessibility bridge with:
 * - Focus-identity snapshot at dictation start (`captureFocusIdentityJson`)
 * - Pre-commit guard (`nativeEvaluateCommitGuard`) blocking cross-field injection
 * - Safe undo (`nativeCanSafelyUndo`) verifying the preceding text matches FxckFlow's edit
 */
class FxckFlowAccessibilityService : AccessibilityService() {

    private var activeInputMethod: FxckFlowAccessibilityInputMethod? = null
    private var lastFocusedPackage: String? = null
    private var editorEpoch = 0L
    private var fieldEpoch = 0L
    private var lastFieldKey: String? = null
    private var lastInjectionFocus: String? = null
    private var lastWindowId: Int? = null
    private var lastEditorClass: String? = null
    private var lastInputType: Int = 0
    private var lastIsPassword = false
    private var lastIsSearch = false
    private var lastInputActive = false
    private var lastInjectedText: String = ""

    override fun onServiceConnected() {
        super.onServiceConnected()
        instance = this
        publishFocusSnapshot()
    }

    override fun onDestroy() {
        if (instance === this) instance = null
        super.onDestroy()
    }

    override fun onCreateInputMethod(): InputMethod {
        val im = FxckFlowAccessibilityInputMethod(this)
        activeInputMethod = im
        return im
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        if (event == null || !FxckFlowService.wantsFocusUpdates()) return
        // The bubble waveform and state indicators never change the target editor.
        if (event.eventType == AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED &&
            event.packageName?.toString() == packageName) return
        if (event.eventType == AccessibilityEvent.TYPE_WINDOWS_CHANGED) {
            publishFocusSnapshot()
            return
        }
        // Window-content events from the recording bubble and keyboard are not editor identity.
        if (event.eventType == AccessibilityEvent.TYPE_VIEW_FOCUSED) {
            val source = event.source
            if (source?.isEditable == true && source.packageName?.toString() != packageName) {
                observeEditorNode(source)
                lastFocusedPackage = source.packageName?.toString()
                lastWindowId = source.windowId
            }
        }
        publishFocusSnapshot()
    }

    override fun onInterrupt() = Unit

    fun currentPackageName(): String? = editorPackage(findFocusedEditableNode())

    fun captureFocusIdentityJson(): String {
        val node = findFocusedEditableNode()
        observeEditorNode(node)
        val cls = node?.className?.toString() ?: lastEditorClass
        val winId = node?.windowId ?: lastWindowId
        return JSONObject().apply {
            put("package_name", editorPackage(node) ?: JSONObject.NULL)
            put("window_id", winId ?: JSONObject.NULL)
            put("editor_class", cls ?: JSONObject.NULL)
            put("input_type", if (lastInputActive) lastInputType else node?.inputType ?: 0)
            put("node_tag", node?.hashCode() ?: JSONObject.NULL)
            put("editor_epoch", editorEpoch)
            put("field_epoch", fieldEpoch)
        }.toString()
    }

    fun copyTextToClipboard(text: String) {
        val cm = getSystemService(CLIPBOARD_SERVICE) as? ClipboardManager ?: return
        cm.setPrimaryClip(ClipData.newPlainText("FxckFlow Dictation", text))
    }

    fun undoLastInjection(): Boolean {
        if (lastInjectedText.isEmpty() || lastInjectionFocus != captureFocusIdentityJson()) return false
        val conn = activeInputMethod?.currentInputConnection ?: return false
        val before = conn.getSurroundingText(lastInjectedText.length, 0, 0)?.text?.toString()
            ?: findFocusedEditableNode()?.text?.toString()
            ?: return false
        if (!FxckFlowNativeBridge.nativeCanSafelyUndo(before, lastInjectedText)) {
            return false
        }
        conn.deleteSurroundingText(lastInjectedText.length, 0)
        lastInjectedText = ""
        return true
    }

    fun injectDictatedTextWithGuard(text: String, startFocusJson: String?): InjectOutcome {
        if (text.isEmpty()) return InjectOutcome.CopiedFallback

        val currentSnapshotJson = buildFocusSnapshotJson(dictationActive = true)
        val started = runCatching { JSONObject(startFocusJson.orEmpty()) }.getOrNull()
        val current = JSONObject(currentSnapshotJson)
        val sameNode = started != null && when {
            !started.isNull("node_tag") || !current.isNull("node_tag") ->
                !started.isNull("node_tag") && !current.isNull("node_tag") &&
                    started.optInt("node_tag") == current.optInt("node_tag")
            else -> current.optBoolean("is_input_connection_alive")
        }
        val sameEpoch = started != null && started.optLong("editor_epoch", -1) == current.optLong("editor_epoch", -2)
        val sameFieldEpoch = started != null && started.optLong("field_epoch", -1) == current.optLong("field_epoch", -2)
        // An IME rebind alone can occur within the same editor; view focus is stronger evidence.
        // If Android doesn't expose a node, the stable active input connection is still required.
        val stableTarget = started != null && !started.isNull("package_name") && sameNode &&
            (if (!started.isNull("node_tag")) sameFieldEpoch else sameEpoch)
        val decision = if (stableTarget) runCatching {
            JSONObject(FxckFlowNativeBridge.nativeEvaluateCommitGuard(startFocusJson.orEmpty(), currentSnapshotJson))
        }.getOrNull()?.optString("decision") else null
        android.util.Log.i("FxckFlowEditor", "commit decision="+decision+" stable="+stableTarget+
            " sameNode="+sameNode+" sameEpoch="+sameEpoch+" sameFieldEpoch="+sameFieldEpoch+
            " packageMatch="+(started?.optString("package_name")==current.optString("package_name"))+
            " windowMatch="+(started?.optInt("window_id",-1)==current.optInt("window_id",-2))+
            " editable="+current.optBoolean("has_editable_focus")+" restricted="+current.optBoolean("is_password_field"))
        if (decision != "proceed") {
            copyTextToClipboard(text)
            return InjectOutcome.BlockedMovedFocus
        }

        // Prefer an observed editor node: Android reports whether ACTION_SET_TEXT succeeded.
        val focusedNode = findFocusedEditableNode()
        if (focusedNode != null && trySetNodeTextViaRust(focusedNode, text)) {
            lastInjectedText = text
            lastInjectionFocus = captureFocusIdentityJson()
            android.util.Log.i("FxckFlowEditor", "Node write acknowledged")
            return InjectOutcome.Injected
        }

        android.util.Log.i("FxckFlowEditor", "Node write unavailable; trying guarded fallback")
        val tiersJson = FxckFlowNativeBridge.nativePlanInsertion(currentSnapshotJson)
        val tiers = runCatching { JSONArray(tiersJson) }.getOrNull() ?: JSONArray()

        for (i in 0 until tiers.length()) {
            when (tiers.optString(i)) {
                "accessibility_input_connection_commit" -> {
                    val conn = activeInputMethod?.currentInputConnection
                    if (conn != null) {
                        conn.commitText(text, 1, null)
                        lastInjectedText = text
                        lastInjectionFocus = captureFocusIdentityJson()
                        return InjectOutcome.Injected
                    }
                }
                "accessibility_node_set_text" -> {
                    val node = findFocusedEditableNode()
                    if (node != null && trySetNodeTextViaRust(node, text)) {
                        lastInjectedText = text
                        lastInjectionFocus = captureFocusIdentityJson()
                        return InjectOutcome.Injected
                    }
                }
                "clipboard_paste" -> {
                    copyTextToClipboard(text)
                    val node = findFocusedEditableNode()
                    if (node != null && node.performAction(AccessibilityNodeInfo.ACTION_PASTE)) {
                        lastInjectedText = text
                        lastInjectionFocus = captureFocusIdentityJson()
                        return InjectOutcome.Injected
                    }
                }
                "clipboard_copy_only" -> {
                    copyTextToClipboard(text)
                    return InjectOutcome.CopiedFallback
                }
            }
        }
        copyTextToClipboard(text)
        return InjectOutcome.CopiedFallback
    }

    private fun trySetNodeTextViaRust(node: AccessibilityNodeInfo, dictated: String): Boolean {
        val existing = if (node.isShowingHintText) "" else node.text?.toString().orEmpty()
        val selStart = node.textSelectionStart.takeIf { it >= 0 }
        val selEnd = node.textSelectionEnd.takeIf { it >= 0 }

        val req = JSONObject().apply {
            put("existing", existing)
            if (selStart != null) put("sel_start_utf16", selStart) else put("sel_start_utf16", JSONObject.NULL)
            if (selEnd != null) put("sel_end_utf16", selEnd) else put("sel_end_utf16", JSONObject.NULL)
            put("dictated", dictated)
        }.toString()

        val resp = runCatching { JSONObject(FxckFlowNativeBridge.nativeComposeNodeEdit(req)) }.getOrNull()
            ?: return false
        val composed = resp.optString("composed_text", "")
        val newCursor = resp.optInt("new_cursor_utf16", composed.length)

        val args = Bundle().apply {
            putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, composed)
        }
        val ok = node.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, args)
        if (ok) {
            val selArgs = Bundle().apply {
                putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, newCursor)
                putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, newCursor)
            }
            node.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION, selArgs)
        }
        return ok
    }

    private fun observeEditorNode(node: AccessibilityNodeInfo?) {
        if (node == null) return
        val key = node.packageName.toString() + ":" + node.windowId + ":" + node.hashCode()
        if (lastFieldKey != key) {
            lastFieldKey = key
            fieldEpoch++
        }
    }

    private fun editorPackage(node: AccessibilityNodeInfo?): String? =
        node?.packageName?.toString() ?: lastFocusedPackage?.takeIf { lastInputActive }

    private fun findFocusedEditableNode(): AccessibilityNodeInfo? {
        // The bubble is an overlay window. Resolve the focused application first.
        val appWindow = windows.firstOrNull {
            it.type == AccessibilityWindowInfo.TYPE_APPLICATION && it.isFocused
        }
        val root = appWindow?.root ?: rootInActiveWindow ?: return null
        val focused = root.findFocus(AccessibilityNodeInfo.FOCUS_INPUT)
        if (focused != null && focused.isEditable) {
            lastEditorClass = focused.className?.toString()
            return focused
        }
        return null
    }

    internal fun refreshFocusForBubble() = publishFocusSnapshot()

    private fun publishFocusSnapshot() {
        if (!FxckFlowService.wantsFocusUpdates()) return
        val focusJson = buildFocusSnapshotJson(dictationActive = false)
        val decisionRaw = FxckFlowNativeBridge.nativeDecideBubbleVisibility(focusJson, true)
        val decision = runCatching { JSONObject(decisionRaw) }.getOrNull() ?: return
        val visible = decision.optString("visibility") == "visible"
        val keyboardTop = runCatching {
            windows.firstOrNull { it.type == android.view.accessibility.AccessibilityWindowInfo.TYPE_INPUT_METHOD }
                ?.let { keyboard -> android.graphics.Rect().also(keyboard::getBoundsInScreen) }
                ?.takeIf { !it.isEmpty && it.top > 0 }?.top
        }.getOrNull()
        _focusObservation.value = FocusObservation(
            keyboardTopPx = keyboardTop,
            packageName = editorPackage(findFocusedEditableNode()),
            isSearchField = decision.optBoolean("is_search_field", false),
            shouldShowBubble = visible,
            showCopyFallback = decision.optBoolean("show_copy_fallback", false),
        )
    }

    private fun buildFocusSnapshotJson(dictationActive: Boolean): String {
        val node = findFocusedEditableNode()
        val conn = activeInputMethod?.currentInputConnection
        val hasEditable = lastInputActive || node != null
        val isPassword = lastIsPassword || (node?.isPassword == true)
        val winId = node?.windowId ?: lastWindowId
        val cls = node?.className?.toString() ?: lastEditorClass
        return JSONObject().apply {
            put("package_name", editorPackage(node) ?: JSONObject.NULL)
            put("window_id", winId ?: JSONObject.NULL)
            put("editor_class", cls ?: JSONObject.NULL)
            put("input_type", if (lastInputActive) lastInputType else node?.inputType ?: 0)
            put("node_tag", node?.hashCode() ?: JSONObject.NULL)
            put("editor_epoch", editorEpoch)
            put("field_epoch", fieldEpoch)
            put("has_editable_focus", hasEditable)
            put("is_password_field", isPassword)
            put("is_search_field", lastIsSearch)
            put("is_keyboard_visible", lastInputActive)
            put("is_own_app", editorPackage(node) == packageName)
            put("has_accessibility_input_connection", conn != null)
            put("is_input_connection_alive", conn != null && lastInputActive)
            put("has_editable_node", node != null)
            put("is_snoozed", false)
            put("dictation_active", dictationActive)
        }.toString()
    }

    private inner class FxckFlowAccessibilityInputMethod(
        service: AccessibilityService,
    ) : InputMethod(service) {
        override fun onStartInput(attribute: EditorInfo, restarting: Boolean) {
            super.onStartInput(attribute, restarting)
            if (!restarting) editorEpoch++
            lastInputActive = attribute.inputType != InputType.TYPE_NULL
            lastInputType = attribute.inputType
            lastFocusedPackage = attribute.packageName ?: lastFocusedPackage
            val variation = attribute.inputType and InputType.TYPE_MASK_VARIATION
            lastIsPassword = variation == InputType.TYPE_TEXT_VARIATION_PASSWORD ||
                variation == InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD ||
                variation == InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
            val imeAction = attribute.imeOptions and EditorInfo.IME_MASK_ACTION
            lastIsSearch = imeAction == EditorInfo.IME_ACTION_SEARCH
            publishFocusSnapshot()
        }

        override fun onFinishInput() {
            super.onFinishInput()
            editorEpoch++
            lastInputActive = false
            lastInputType = 0
            publishFocusSnapshot()
        }
    }

    companion object {
        @Volatile
        var instance: FxckFlowAccessibilityService? = null
            private set

        private val _focusObservation = MutableStateFlow(FocusObservation())
        val focusObservation: StateFlow<FocusObservation> = _focusObservation.asStateFlow()
    }
}
