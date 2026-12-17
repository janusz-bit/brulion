// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.file.Files
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference

/**
 * Pure JVM unit tests for [AutomationReceiver] truthful broadcast results and
 * [BrulionAndroidPlugin.AutomationCallRegistry] async WebView dispatch/timeout handling.
 */
class AutomationReceiverTest {
  private val now = YmdDateTime(YmdDate(2026, 12, 17), HmTime(10, 30))
  private val validKey = "abcdefghijklmnopqrstuvwxyz234567"

  private fun withVaultConfig(
    uriPolicy: String,
    vaultId: String = "/storage/emulated/0/Brulion ąćęłńóśźż",
    storedKey: String = validKey,
    block: (File, String) -> Unit,
  ) {
    val dir = Files.createTempDirectory("brulion-auto-recv-test").toFile()
    try {
      File(dir, "shell-state.json").writeText("""{"uriPolicy":"$uriPolicy"}""", Charsets.UTF_8)
      if (storedKey.isNotEmpty()) {
        val secrets = File(dir, "secrets").apply { mkdirs() }
        File(secrets, "automation-keys.json").writeText("""{"$vaultId":"$storedKey"}""", Charsets.UTF_8)
      }
      block(dir, vaultId)
    } finally {
      dir.deleteRecursively()
    }
  }

  @Test
  fun rejectsLinksOffImmediatelyEvenWhileAppIsAttached() {
    withVaultConfig(uriPolicy = "off") { configDir, vaultId ->
      val liveCalls = AtomicInteger(0)
      val resultRef = AtomicReference<JSONObject>()
      val uri =
        "brulion://task?text=%C5%BB%C3%B3%C5%82w+%C4%85%C4%87%C4%99%C5%82%C5%84%C3%B3%C5%9B%C5%BA%C5%BC" +
          "&remind=2027-01-02%2009:00&alarm=true&due=2027-01-03&priority=high&key=$validKey"

      AutomationReceiver.handleRequest(
        uri = uri,
        requestId = "req-off",
        configDir = configDir,
        vaultId = vaultId,
        locked = false,
        isAttached = true,
        now = now,
        liveDispatcher = { _, _ -> liveCalls.incrementAndGet() },
        quickAdd = { _, _ -> QuickAdd.Outcome.WRITTEN },
        onComplete = { resultRef.set(it) },
      )

      assertEquals(0, liveCalls.get())
      val result = resultRef.get()
      assertNotNull(result)
      assertFalse(result.optBoolean("ok", true))
      assertEquals("links_off", result.optString("error"))
      assertEquals("task", result.optString("action"))
      assertEquals("req-off", result.optString("id"))
      assertFalse(result.optBoolean("keyed", true))
    }
  }

  @Test
  fun propagatesTruthfulLiveExecutionSuccessAndRefusalsWhileAttached() {
    withVaultConfig(uriPolicy = "key") { configDir, vaultId ->
      val keyedTaskUri =
        "brulion://task?text=%C5%BB%C3%B3%C5%82w+%C4%85%C4%87%C4%99%C5%82%C5%84%C3%B3%C5%9B%C5%BA%C5%BC" +
          "&remind=2027-01-02%2009:00&alarm=true&due=2027-01-03&priority=high&key=$validKey"

      // 1. Keyed task execution succeeds -> reports ok=true with path, 1-based line, message, keyed=true.
      val okRef = AtomicReference<JSONObject>()
      AutomationReceiver.handleRequest(
        uri = keyedTaskUri,
        requestId = "req-ok",
        configDir = configDir,
        vaultId = vaultId,
        locked = false,
        isAttached = true,
        now = now,
        liveDispatcher = { dispatchedUri, onDone ->
          assertEquals(keyedTaskUri, dispatchedUri)
          onDone(
            AutomationReceiver.LiveDispatchState.DISPATCHED,
            JSONObject()
              .put("ok", true)
              .put("action", "task")
              .put("path", "journals/2026-12-17.md")
              .put("line", 7)
              .put("message", "Executed task")
              .put("keyed", true),
          )
        },
        quickAdd = { _, _ -> QuickAdd.Outcome.WRITTEN },
        onComplete = { okRef.set(it) },
      )
      val okResult = okRef.get()
      assertNotNull(okResult)
      assertTrue(okResult.optBoolean("ok"))
      assertTrue(okResult.optBoolean("keyed"))
      assertEquals("journals/2026-12-17.md", okResult.optString("path"))
      assertEquals(7, okResult.optInt("line"))
      assertEquals("Executed task", okResult.optString("message"))

      // 2. Unkeyed write refused by live policy -> reports ok=false, error=key_required instead of ok=true.
      val refusedRef = AtomicReference<JSONObject>()
      AutomationReceiver.handleRequest(
        uri = "brulion://task?text=%C5%BB%C3%B3%C5%82w&due=2027-01-03",
        requestId = "req-unkeyed",
        configDir = configDir,
        vaultId = vaultId,
        locked = false,
        isAttached = true,
        now = now,
        liveDispatcher = { _, onDone ->
          onDone(
            AutomationReceiver.LiveDispatchState.DISPATCHED,
            JSONObject()
              .put("ok", false)
              .put("action", "task")
              .put("error", "key_required")
              .put("message", "Refused by policy (key_required)")
              .put("keyed", false),
          )
        },
        quickAdd = { _, _ -> QuickAdd.Outcome.WRITTEN },
        onComplete = { refusedRef.set(it) },
      )
      val refused = refusedRef.get()
      assertNotNull(refused)
      assertFalse(refused.optBoolean("ok", true))
      assertEquals("key_required", refused.optString("error"))
      assertFalse(refused.optBoolean("keyed", true))
      assertEquals("", refused.optString("path"))

      // 3. Keyed append failing on missing heading -> reports ok=false, error=heading_not_found.
      val planFailRef = AtomicReference<JSONObject>()
      AutomationReceiver.handleRequest(
        uri = "brulion://append?page=Notatki&heading=Brak&text=Cze%C5%9B%C4%87&key=$validKey",
        requestId = "req-no-heading",
        configDir = configDir,
        vaultId = vaultId,
        locked = false,
        isAttached = true,
        now = now,
        liveDispatcher = { _, onDone ->
          onDone(
            AutomationReceiver.LiveDispatchState.DISPATCHED,
            JSONObject()
              .put("ok", false)
              .put("action", "append")
              .put("error", "heading_not_found")
              .put("message", "heading_not_found: Brak")
              .put("keyed", true),
          )
        },
        quickAdd = { _, _ -> QuickAdd.Outcome.WRITTEN },
        onComplete = { planFailRef.set(it) },
      )
      val planFail = planFailRef.get()
      assertNotNull(planFail)
      assertFalse(planFail.optBoolean("ok", true))
      assertEquals("heading_not_found", planFail.optString("error"))
    }
  }

  @Test
  fun fallsBackTruthfullyWhenAttachedWebViewIsLockedOrUnavailable() {
    withVaultConfig(uriPolicy = "ask") { configDir, vaultId ->
      // 1. Keyed lossless task while locked queues into QuickAdd / WidgetInbox and reports queued.
      val queuedRef = AtomicReference<JSONObject>()
      AutomationReceiver.handleRequest(
        uri = "brulion://task?text=Zamek+%C4%85%C4%87%C4%99%C5%82%C5%84%C3%B3%C5%9B%C5%BA%C5%BC&due=2027-01-03&time=08:15&alarm=true&key=$validKey",
        requestId = "req-locked-queued",
        configDir = configDir,
        vaultId = vaultId,
        locked = true,
        isAttached = true,
        now = now,
        liveDispatcher = { _, onDone ->
          onDone(AutomationReceiver.LiveDispatchState.UNAVAILABLE, null)
        },
        quickAdd = { action, _ ->
          assertEquals("2027-01-03", action.date)
          assertEquals("08:15", action.time)
          assertTrue(action.alarm)
          QuickAdd.Outcome.QUEUED
        },
        onComplete = { queuedRef.set(it) },
      )
      val queued = queuedRef.get()
      assertNotNull(queued)
      assertTrue(queued.optBoolean("ok"))
      assertEquals("queued", queued.optString("message"))

      // 2. Lossy targeting params (e.g. heading/priority) while locked cannot be queued -> ok=false, error=locked.
      val lossyLockedRef = AtomicReference<JSONObject>()
      AutomationReceiver.handleRequest(
        uri = "brulion://task?text=%C5%BB%C3%B3%C5%82w&priority=high&key=$validKey",
        requestId = "req-locked-lossy",
        configDir = configDir,
        vaultId = vaultId,
        locked = true,
        isAttached = true,
        now = now,
        liveDispatcher = { _, onDone ->
          onDone(AutomationReceiver.LiveDispatchState.UNAVAILABLE, null)
        },
        quickAdd = { _, _ -> QuickAdd.Outcome.QUEUED },
        onComplete = { lossyLockedRef.set(it) },
      )
      val lossyLocked = lossyLockedRef.get()
      assertNotNull(lossyLocked)
      assertFalse(lossyLocked.optBoolean("ok", true))
      assertEquals("locked", lossyLocked.optString("error"))

      // 3. UI navigation URI while locked -> ok=false, error=locked (never ok=true).
      val pairLockedRef = AtomicReference<JSONObject>()
      AutomationReceiver.handleRequest(
        uri = "brulion://pair?url=https%3A%2F%2Fexample.ts.net%3A9443&code=ABCD-EFGH",
        requestId = "req-locked-pair",
        configDir = configDir,
        vaultId = vaultId,
        locked = true,
        isAttached = true,
        now = now,
        liveDispatcher = { _, onDone ->
          onDone(AutomationReceiver.LiveDispatchState.UNAVAILABLE, null)
        },
        quickAdd = { _, _ -> QuickAdd.Outcome.QUEUED },
        onComplete = { pairLockedRef.set(it) },
      )
      val pairLocked = pairLockedRef.get()
      assertNotNull(pairLocked)
      assertFalse(pairLocked.optBoolean("ok", true))
      assertEquals("locked", pairLocked.optString("error"))
    }
  }

  @Test
  fun callRegistryHandlesAsyncReportUnavailableEvalAndTimeoutWithinReceiverBounds() {
    val scheduler = Executors.newSingleThreadScheduledExecutor()
    try {
      val registry = BrulionAndroidPlugin.AutomationCallRegistry(scheduler)

      // 1. Safe script quoting with Polish diacritics, quotes, and line separators.
      val script = BrulionAndroidPlugin.AutomationCallRegistry.buildDispatchScript(
        "brulion://task?text=Żółw \"ąćęłńóśźż\"\u2028\u2029",
        "tok-1",
      )
      assertTrue(script.contains("__BRULION_RUN_AUTOMATION_URI__"))
      assertTrue(script.contains("__BRULION_ANDROID_AUTOMATION__"))
      assertFalse(script.contains("\u2028"))
      assertFalse(script.contains("\u2029"))

      // 2. Non-"dispatched" evaluateJavascript callback resolves UNAVAILABLE immediately.
      val unavailState = AtomicReference<AutomationReceiver.LiveDispatchState>()
      val unavailJson = AtomicReference<JSONObject?>()
      val tokUnavail = registry.begin(timeoutMs = 2_000L) { state, json ->
        unavailState.set(state)
        unavailJson.set(json)
      }
      registry.onEvaluateResult(tokUnavail, "\"unavailable\"")
      assertEquals(AutomationReceiver.LiveDispatchState.UNAVAILABLE, unavailState.get())
      assertNull(unavailJson.get())

      // 3. Dispatched call resolved by reportResult completes once and ignores duplicate reports.
      val reportCount = AtomicInteger(0)
      val reportedJson = AtomicReference<JSONObject?>()
      val tokOk = registry.begin(timeoutMs = 2_000L) { state, json ->
        assertEquals(AutomationReceiver.LiveDispatchState.DISPATCHED, state)
        reportCount.incrementAndGet()
        reportedJson.set(json)
      }
      registry.onEvaluateResult(tokOk, "\"dispatched\"")
      registry.onReportResult(tokOk, """{"ok":true,"action":"task","path":"journals/2026-12-17.md","line":2}""")
      registry.onReportResult(tokOk, """{"ok":false,"error":"duplicate"}""")
      assertEquals(1, reportCount.get())
      assertTrue(reportedJson.get()!!.optBoolean("ok"))

      // 4. Hung WebView times out cleanly with ok=false, error=timeout.
      val latch = CountDownLatch(1)
      val timeoutJson = AtomicReference<JSONObject?>()
      val tokTimeout = registry.begin(timeoutMs = 40L) { state, json ->
        assertEquals(AutomationReceiver.LiveDispatchState.DISPATCHED, state)
        timeoutJson.set(json)
        latch.countDown()
      }
      registry.onEvaluateResult(tokTimeout, "\"dispatched\"")
      assertTrue(latch.await(1, TimeUnit.SECONDS))
      assertFalse(timeoutJson.get()!!.optBoolean("ok", true))
      assertEquals("timeout", timeoutJson.get()!!.optString("error"))
    } finally {
      scheduler.shutdownNow()
    }
  }
}
