// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.util.Collections
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executor
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.TimeUnit

/**
 * The plugin's cold start hands its Binder calls (notification channels, launcher shortcuts) to
 * `worker` through [OffMainThread] instead of making them on the UI thread in `load` (plain JVM:
 * no Android API is called).
 */
class OffMainThreadTest {
  private val errors = Collections.synchronizedList(mutableListOf<Pair<String, Throwable>>())
  private val onError: (String, Throwable) -> Unit = { what, e -> errors.add(what to e) }

  @Test
  fun tasksRunInOrderOnTheExecutorWithoutHoldingUpTheCaller() {
    val executor = Executors.newSingleThreadExecutor { r -> Thread(r, "brulion-test-worker") }
    try {
      val caller = Thread.currentThread()
      val release = CountDownLatch(1)
      val done = CountDownLatch(1)
      val ran = Collections.synchronizedList(mutableListOf<String>())
      val threads = Collections.synchronizedList(mutableListOf<Thread>())
      val accepted = OffMainThread.run(
        executor,
        listOf(
          OffMainThread.Task("notification channels") {
            // Waits for the caller: had `run` called it in place, the caller would never get here.
            assertTrue(release.await(5, TimeUnit.SECONDS))
            threads.add(Thread.currentThread())
            ran.add("channels")
          },
          OffMainThread.Task("launcher shortcuts") {
            threads.add(Thread.currentThread())
            ran.add("shortcuts")
            done.countDown()
          }
        ),
        onError
      )
      assertTrue(accepted)
      assertTrue("nothing ran on the caller's thread", ran.isEmpty())
      release.countDown()
      assertTrue(done.await(5, TimeUnit.SECONDS))
      assertEquals(listOf("channels", "shortcuts"), ran.toList())
      threads.forEach {
        assertNotEquals(caller, it)
        assertEquals("brulion-test-worker", it.name)
      }
      assertTrue(errors.isEmpty())
    } finally {
      executor.shutdownNow()
    }
  }

  @Test
  fun aShutDownWorkerIsReportedInsteadOfThrowing() {
    // The activity was destroyed during the start: `onActivityDestroyed` shut `worker` down.
    val executor = Executors.newCachedThreadPool()
    executor.shutdownNow()
    var ran = false
    val accepted = OffMainThread.run(
      executor,
      listOf(
        OffMainThread.Task("notification channels") { ran = true },
        OffMainThread.Task("launcher shortcuts") { ran = true }
      ),
      onError
    )
    assertFalse(accepted)
    assertFalse(ran)
    assertEquals(1, errors.size)
    assertEquals("notification channels, launcher shortcuts", errors[0].first)
    assertTrue(errors[0].second is RejectedExecutionException)
  }

  @Test
  fun aFailingTaskIsReportedAndTheNextStillRuns() {
    val ran = mutableListOf<String>()
    val accepted = OffMainThread.run(
      Executor { it.run() },
      listOf(
        OffMainThread.Task("notification channels") { throw SecurityException("zażółć gęślą jaźń") },
        OffMainThread.Task("launcher shortcuts") { throw NoSuchMethodError("ShortcutManager") },
        OffMainThread.Task("last") { ran.add("last") }
      ),
      onError
    )
    assertTrue(accepted)
    assertEquals(listOf("last"), ran)
    assertEquals(listOf("notification channels", "launcher shortcuts"), errors.map { it.first })
    assertTrue(errors[0].second is SecurityException)
    assertEquals("zażółć gęślą jaźń", errors[0].second.message)
    assertTrue(errors[1].second is NoSuchMethodError)
  }

  @Test
  fun aReporterThatThrowsDoesNotTakeTheWorkerDown() {
    val ran = mutableListOf<String>()
    OffMainThread.run(
      Executor { it.run() },
      listOf(
        OffMainThread.Task("first") { throw IllegalStateException("boom") },
        OffMainThread.Task("second") { ran.add("second") }
      )
    ) { _, _ -> throw IllegalStateException("the log is gone") }
    assertEquals(listOf("second"), ran)
  }

  @Test
  fun anInterruptedWorkerStopsBeforeTheNextTask() {
    // `worker.shutdownNow()` interrupts the running task's thread: what is left is dropped.
    val executor = Executors.newSingleThreadExecutor()
    try {
      val done = CountDownLatch(1)
      val ran = Collections.synchronizedList(mutableListOf<String>())
      OffMainThread.run(
        executor,
        listOf(
          OffMainThread.Task("first") {
            ran.add("first")
            Thread.currentThread().interrupt()
          },
          OffMainThread.Task("second") { ran.add("second") }
        ),
        onError
      )
      executor.execute { done.countDown() }
      assertTrue(done.await(5, TimeUnit.SECONDS))
      assertEquals(listOf("first"), ran.toList())
      assertTrue(errors.isEmpty())
    } finally {
      executor.shutdownNow()
    }
  }

  @Test
  fun noTasksIsNothingToDo() {
    val executor = Executors.newSingleThreadExecutor()
    executor.shutdownNow()
    assertTrue(OffMainThread.run(executor, emptyList(), onError))
    assertTrue(errors.isEmpty())
  }

  @Test
  fun pluginLoadLeavesItsBinderCallsToTheWorker() {
    val body = loadBody(pluginSource())
    assertFalse(
      "load() must not create notification channels on the UI thread:\n$body",
      Regex("""^\s*ReminderNotifier\.ensureChannels\(""", RegexOption.MULTILINE).containsMatchIn(body)
    )
    assertFalse(
      "load() must not publish launcher shortcuts on the UI thread:\n$body",
      Regex("""^\s*QuickEntry\.publishShortcuts\(""", RegexOption.MULTILINE).containsMatchIn(body)
    )
    assertTrue(body.contains("OffMainThread.run("))
    assertTrue(body.contains("ReminderNotifier.ensureChannels(activity)"))
    assertTrue(body.contains("publishDefaultShortcuts()"))
    // What the WebView needs at once stays on the immediate path.
    for (call in listOf("configureNativeChrome(", "applySystemBars(", "registerLifecycleCallbacks()", "flushPendingBridgeQueues()")) {
      assertTrue("load() still calls $call", body.contains(call))
    }
  }

  private fun pluginSource(): String {
    val relative = "src/main/java/io/github/januszbit/brulion/android/BrulionAndroidPlugin.kt"
    var dir: File? = File(System.getProperty("user.dir")).absoluteFile
    while (dir != null) {
      for (candidate in listOf(File(dir, relative), File(dir, "android/$relative"))) {
        if (candidate.isFile) return candidate.readText()
      }
      dir = dir.parentFile
    }
    throw AssertionError("cannot find $relative from ${System.getProperty("user.dir")}")
  }

  /** The body of `override fun load(webView: WebView)`, up to its closing brace. */
  private fun loadBody(source: String): String {
    val start = source.indexOf("override fun load(webView: WebView) {")
    assertTrue("load(webView) is in the plugin", start >= 0)
    var depth = 0
    var i = source.indexOf('{', start)
    val bodyStart = i
    while (i < source.length) {
      when (source[i]) {
        '{' -> depth++
        '}' -> {
          depth--
          if (depth == 0) return source.substring(bodyStart, i + 1)
        }
      }
      i++
    }
    throw AssertionError("load(webView) has no closing brace")
  }
}
