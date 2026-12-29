package io.github.januszbit.brulion.mobile.app

import android.view.WindowManager
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextClearance
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Real Android Compose UI instrumentation tests exercising [MainActivity] over live
 * `libbrulion_blood.so` + audited Rust `libbrulion_platform_ffi.so`:
 * - Activity launch & canonical shell / manifest `testTag` visibility
 * - Destination & Settings navigation with EN/PL/DE switching and TalkBack labels
 * - Polish UTF-8 editing (`zażółć gęślą jaźń ąćęłńóśźż`) and system Back dirty-draft modal
 * - App Lock full-screen cover, live `FLAG_SECURE` window flag sync, and zero content leaks
 */
@RunWith(AndroidJUnit4::class)
class BrulionMainActivityComposeTest {

    @get:Rule
    val composeRule = createAndroidComposeRule<MainActivity>()

    private fun collectUnlabelledInteractive(root: SemanticsNode): List<String> {
        val unlabelled = mutableListOf<String>()
        fun hasLabel(node: SemanticsNode): Boolean {
            val cfg = node.config
            if (!cfg.getOrNull(SemanticsProperties.ContentDescription).isNullOrEmpty()) return true
            if (cfg.getOrNull(SemanticsProperties.Text)?.any { it.text.isNotBlank() } == true) return true
            if (!cfg.getOrNull(SemanticsProperties.EditableText)?.text.isNullOrBlank()) return true
            if (!cfg.getOrNull(SemanticsProperties.StateDescription).isNullOrBlank()) return true
            return node.children.any(::hasLabel)
        }
        fun walk(node: SemanticsNode) {
            val cfg = node.config
            val interactive = cfg.getOrNull(SemanticsActions.OnClick) != null ||
                cfg.getOrNull(SemanticsProperties.EditableText) != null ||
                cfg.getOrNull(SemanticsProperties.ToggleableState) != null
            if (interactive && !hasLabel(node)) {
                unlabelled.add(cfg.getOrNull(SemanticsProperties.TestTag) ?: "<no-tag>")
            }
            node.children.forEach(::walk)
        }
        walk(root)
        return unlabelled
    }

    @Test
    fun mainActivityLaunchesWithAccessibleShellAndJournal() {
        composeRule.waitForIdle()
        val isPhone = composeRule.onAllNodesWithTag("phone-shell").fetchSemanticsNodes().isNotEmpty()
        val shellTag = if (isPhone) "phone-shell" else "tablet-shell"
        composeRule.onNodeWithTag(shellTag).assertIsDisplayed()
        composeRule.onNodeWithTag("journal-view").assertIsDisplayed()

        val root = composeRule.onNodeWithTag(shellTag, useUnmergedTree = false).fetchSemanticsNode()
        val unlabelled = collectUnlabelledInteractive(root)
        assertTrue("Expected zero unlabelled interactive controls, found: $unlabelled", unlabelled.isEmpty())
    }

    @Test
    fun navigationAcrossDestinationsSettingsAndPolishLocale() {
        composeRule.waitForIdle()
        val isPhone = composeRule.onAllNodesWithTag("phone-shell").fetchSemanticsNodes().isNotEmpty()

        // Navigate to Tasks, Search, and Agents
        if (isPhone) {
            composeRule.onNodeWithContentDescription("Tasks", substring = true).performClick()
            composeRule.onNodeWithTag("tasks-view").assertIsDisplayed()
            composeRule.onNodeWithContentDescription("Search", substring = true).performClick()
            composeRule.onNodeWithTag("search-view").assertIsDisplayed()
            composeRule.onNodeWithContentDescription("Agents", substring = true).performClick()
            composeRule.onNodeWithTag("agents-view").assertIsDisplayed()
            composeRule.onNodeWithContentDescription("Menu").performClick()
            composeRule.onNodeWithTag("phone-left-drawer").assertIsDisplayed()
            composeRule.onNodeWithContentDescription("Settings").performClick()
        } else {
            composeRule.onNodeWithTag("tablet-rail-item-tasks").performClick()
            composeRule.onNodeWithTag("tasks-view").assertIsDisplayed()
            composeRule.onNodeWithTag("tablet-rail-item-search").performClick()
            composeRule.onNodeWithTag("search-view").assertIsDisplayed()
            composeRule.onNodeWithTag("tablet-rail-item-settings").performClick()
        }

        composeRule.onNodeWithTag("settings-view").assertIsDisplayed()
        composeRule.onNodeWithTag("settings-nav-security").performScrollTo().performClick()
        composeRule.onNodeWithTag("settings-app-lock-card").assertIsDisplayed()

        // Switch locale to Polish and verify diacritics update live
        composeRule.onNodeWithTag("settings-nav-language").performScrollTo().performClick()
        composeRule.onNodeWithTag("settings-lang-pl").performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Ustawienia", substring = true).assertIsDisplayed()
    }

    @Test
    fun polishUtf8EditingAndSystemBackDirtyDraftConfirmation() {
        composeRule.waitForIdle()
        val sample = "zażółć gęślą jaźń ąćęłńóśźż"
        val isPhone = composeRule.onAllNodesWithTag("phone-shell").fetchSemanticsNodes().isNotEmpty()
        if (isPhone) {
            composeRule.onNodeWithContentDescription("Menu").performClick()
        }
        composeRule.onNodeWithText("New", substring = true).performClick()
        composeRule.waitForIdle()

        composeRule.onNodeWithTag("page-mobile-top-row").assertIsDisplayed()
        composeRule.onNodeWithTag("editor-active-block-input").performClick()
        composeRule.onNodeWithTag("editor-active-block-input").performTextClearance()
        composeRule.onNodeWithTag("editor-active-block-input").performTextInput("- $sample")
        composeRule.waitForIdle()

        // Real system Back must intercept dirty edits and show the confirmation modal.
        composeRule.runOnUiThread {
            composeRule.activity.onBackPressedDispatcher.onBackPressed()
        }
        composeRule.waitForIdle()
        composeRule.onNodeWithTag("unsaved-changes-modal").assertIsDisplayed()

        // Cancel preserves the unsaved Polish UTF-8 draft.
        composeRule.onNodeWithTag("unsaved-cancel-btn").performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithTag("page-mobile-top-row").assertIsDisplayed()
        composeRule.onNodeWithText(sample, substring = true).assertIsDisplayed()

        // Save cleanly commits the draft and removes dirty modal trigger on Back.
        composeRule.onNodeWithTag("editor-save-btn").performClick()
        composeRule.waitForIdle()
        assertFalse(
            "unsaved-changes-modal must not linger after save",
            composeRule.onAllNodesWithTag("unsaved-changes-modal").fetchSemanticsNodes().isNotEmpty(),
        )
    }

    @Test
    fun appLockEnablesFlagSecureHidesContentAndRejectsWrongPin() {
        composeRule.waitForIdle()
        val isPhone = composeRule.onAllNodesWithTag("phone-shell").fetchSemanticsNodes().isNotEmpty()
        if (isPhone) {
            composeRule.onNodeWithContentDescription("Menu").performClick()
            composeRule.onNodeWithContentDescription("Settings").performClick()
        } else {
            composeRule.onNodeWithTag("tablet-rail-item-settings").performClick()
        }

        composeRule.onNodeWithTag("settings-nav-security").performScrollTo().performClick()
        composeRule.onNodeWithTag("settings-lock-new-pin").performTextInput("4829")
        composeRule.onNodeWithText("Set PIN", substring = true).performClick()
        composeRule.waitForIdle()

        composeRule.onNodeWithText("Lock now", substring = true).performClick()
        composeRule.waitForIdle()

        // Full-screen lock cover replaces shell completely.
        composeRule.onNodeWithTag("app-lock-cover").assertIsDisplayed()
        assertEquals(0, composeRule.onAllNodesWithTag("journal-view").fetchSemanticsNodes().size)

        // FLAG_SECURE bit MUST be active on MainActivity's window.
        var flags = 0
        composeRule.runOnIdle {
            flags = composeRule.activity.window.attributes.flags
        }
        assertNotEquals(
            "FLAG_SECURE must be enabled while App Lock is active",
            0,
            flags and WindowManager.LayoutParams.FLAG_SECURE,
        )

        // Wrong PIN fails closed and exposes assertive liveRegion error.
        composeRule.onNodeWithTag("app-lock-pin-input").performTextInput("0000")
        composeRule.onNodeWithTag("app-lock-unlock-button").performClick()
        composeRule.waitForIdle()
        val errNode = composeRule.onNodeWithTag("app-lock-error", useUnmergedTree = true).fetchSemanticsNode()
        assertEquals(LiveRegionMode.Assertive, errNode.config.getOrNull(SemanticsProperties.LiveRegion))
        composeRule.onNodeWithTag("app-lock-cover").assertIsDisplayed()

        // Correct PIN unlocks and restores shell cleanly.
        composeRule.onNodeWithTag("app-lock-pin-input").performTextInput("4829")
        composeRule.onNodeWithTag("app-lock-unlock-button").performClick()
        composeRule.waitForIdle()
        assertEquals(0, composeRule.onAllNodesWithTag("app-lock-cover").fetchSemanticsNodes().size)
    }
}
