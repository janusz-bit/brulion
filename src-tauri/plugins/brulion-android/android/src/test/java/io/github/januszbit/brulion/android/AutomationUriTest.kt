// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AutomationUriTest {
  /** Extras as a map: strings answer [string], everything answers [parameter] as text. */
  private class MapExtras(private val values: Map<String, Any?>) : Automation.RequestExtras {
    val reads = ArrayList<String>()

    override fun keys(): Set<String> = values.keys

    override fun string(key: String): String? {
      reads.add(key)
      return values[key] as? String
    }

    override fun parameter(key: String): String? {
      reads.add(key)
      return when (val value = values[key]) {
        is CharSequence, is Boolean, is Int, is Long -> value.toString()
        else -> null
      }
    }

    override fun sharedText(): String? {
      reads.add(SHARED_TEXT)
      return values[SHARED_TEXT]?.toString()
    }
  }

  private fun extras(vararg pairs: Pair<String, Any?>) = MapExtras(linkedMapOf(*pairs))

  // --- withParams ------------------------------------------------------------------------------

  @Test
  fun withParamsWithoutParamsKeepsTheBaseByteForByte() {
    val base = "brulion://capture?text=a%20b&&x=%ZZ#frag"
    assertEquals(base, Automation.withParams(base, emptyMap()))
  }

  @Test
  fun withParamsAddsAQueryToABareAction() {
    assertEquals("brulion://today?date=jutro", Automation.withParams("brulion://today", mapOf("date" to "jutro")))
    assertEquals("brulion://today?date=jutro", Automation.withParams("brulion://today?", mapOf("date" to "jutro")))
  }

  @Test
  fun withParamsReplacesExistingParametersWhateverTheirCaseOrEncoding() {
    assertEquals(
      "brulion://capture?key=k&text=nowy",
      Automation.withParams("brulion://capture?text=stary&key=k", mapOf("text" to "nowy"))
    )
    // "T%65xt" decodes to "Text", and " TEXT " trims and lower-cases to "text": both are replaced.
    assertEquals(
      "brulion://capture?page=Zakupy&text=nowy",
      Automation.withParams("brulion://capture?T%65xt=a&page=Zakupy&+TEXT+=b", mapOf("text" to "nowy"))
    )
    // Empty pairs are dropped, the order of the kept ones stays.
    assertEquals(
      "brulion://append?page=A&heading=H&text=t",
      Automation.withParams("brulion://append?&page=A&&heading=H&", mapOf("text" to "t"))
    )
  }

  @Test
  fun withParamsDropsTheOtherNotebookAlias() {
    assertEquals(
      "brulion://open?page=Dom&vault=Praca",
      Automation.withParams("brulion://open?notebook=Prywatny&page=Dom", mapOf("vault" to "Praca"))
    )
    assertEquals(
      "brulion://open?page=Dom&notebook=Praca",
      Automation.withParams("brulion://open?Vault=Prywatny&page=Dom", mapOf("notebook" to "Praca"))
    )
    assertEquals(
      "brulion://open?page=Dom&vault=Praca",
      Automation.withParams("brulion://open?vault=Prywatny&page=Dom&notebook=Stary", mapOf("vault" to "Praca"))
    )
    // Without either alias given, both stay.
    assertEquals(
      "brulion://open?notebook=A&page=Dom",
      Automation.withParams("brulion://open?notebook=A&page=Old", mapOf("page" to "Dom"))
    )
  }

  @Test
  fun withParamsEncodesDiacriticsAndReservedCharacters() {
    val text = "ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ & = # % + ? / 100%"
    val uri = Automation.withParams("brulion://capture", mapOf("text" to text))!!
    assertEquals(text, Automation.paramOf(uri, "text"))
    assertEquals("brulion://capture?text=%C4%85%C4%87+%26%3D%23%25",
      Automation.withParams("brulion://capture", mapOf("text" to "ąć &=#%")))
    assertEquals("brulion://capture?text=%C5%82%C5%84%C3%B3%C5%9B%C5%BA%C5%BC",
      Automation.withParams("brulion://capture", mapOf("text" to "łńóśźż")))
    // Nothing but the encoded name and value: no raw "&", "=", "#" or space can split the query.
    val query = uri.substringAfter('?')
    assertEquals(1, query.split('&').size)
    assertFalse(query.contains('#'))
    assertFalse(query.contains(' '))
    assertEquals("capture", Automation.actionOf(uri))
    // Names are encoded too.
    assertEquals("brulion://run?x-source=Tasker+%C5%BC",
      Automation.withParams("brulion://run", mapOf("x-source" to "Tasker ż")))
  }

  @Test
  fun withParamsKeepsUndecodableExistingPairsUntouched() {
    // A malformed "%" in a kept pair is not decoded, re-encoded or dropped.
    assertEquals(
      "brulion://capture?page=100%&text=t",
      Automation.withParams("brulion://capture?page=100%&text=old", mapOf("text" to "t"))
    )
  }

  // --- requestUri ------------------------------------------------------------------------------

  @Test
  fun requestUriNeedsSomethingUsable() {
    assertNull(Automation.requestUri(null, null))
    assertNull(Automation.requestUri("https://example.com", null))
    assertNull(Automation.requestUri("", extras()))
    assertNull(Automation.requestUri(null, extras("text" to "only text")))
    assertNull(Automation.requestUri(null, extras(Automation.EXTRA_ACTION to "")))
    assertNull(Automation.requestUri(null, extras(Automation.EXTRA_ACTION to "   ")))
    assertNull(Automation.requestUri(null, extras(Automation.EXTRA_ACTION to "cap ture")))
    assertNull(Automation.requestUri(null, extras(Automation.EXTRA_ACTION to "../open")))
    assertNull(Automation.requestUri(null, extras(Automation.EXTRA_ACTION to "open?page=x")))
    assertNull(Automation.requestUri(null, extras(Automation.EXTRA_ACTION to "capture2")))
    // A non-string action or uri extra is not read as one.
    assertNull(Automation.requestUri(null, extras(Automation.EXTRA_ACTION to 7)))
    assertNull(Automation.requestUri(null, extras(Automation.EXTRA_URI to StringBuilder("brulion://today"))))
  }

  @Test
  fun requestUriPrefersDataThenUriExtraThenAction() {
    assertEquals("brulion://today", Automation.requestUri("  brulion://today \n", null))
    assertEquals("WEB+BRULION://today", Automation.requestUri("WEB+BRULION://today", extras()))
    assertEquals(
      "brulion://daily",
      Automation.requestUri("brulion://daily", extras(Automation.EXTRA_URI to "brulion://today", Automation.EXTRA_ACTION to "open"))
    )
    assertEquals(
      "brulion://today",
      Automation.requestUri("https://example.com", extras(Automation.EXTRA_URI to " brulion://today ", Automation.EXTRA_ACTION to "open"))
    )
    assertEquals(
      "brulion://open",
      Automation.requestUri(null, extras(Automation.EXTRA_URI to "https://example.com", Automation.EXTRA_ACTION to " open "))
    )
    assertEquals("brulion://x-callback-url", Automation.requestUri(null, extras(Automation.EXTRA_ACTION to "x-callback-url")))
  }

  @Test
  fun requestUriReadsTheUriExtraOnlyWhenTheDataIsNotAnAddress() {
    val given = extras(Automation.EXTRA_URI to "brulion://today")
    assertEquals("brulion://daily", Automation.requestUri("brulion://daily", given))
    assertFalse(Automation.EXTRA_URI in given.reads)
  }

  @Test
  fun requestUriFallsBackToTheCommandExtra() {
    // "command" is also a parameter, so it is added to the address as well.
    assertEquals("brulion://today?command=today", Automation.requestUri(null, extras("command" to "today")))
    assertEquals(
      "brulion://run?command=today",
      Automation.requestUri(null, extras(Automation.EXTRA_ACTION to "run", "command" to "today"))
    )
  }

  @Test
  fun requestUriAddsKnownParametersLowerCasedAndSkipsOthers() {
    val uri = Automation.requestUri(
      null,
      extras(
        Automation.EXTRA_ACTION to "task",
        "TEXT" to "Zadzwonić do mamy",
        "Remind" to "jutro o 18",
        "alarm" to true,
        "priority" to 2,
        "line" to 12L,
        "unknown" to "x",
        Automation.EXTRA_QUIET to true,
        Automation.EXTRA_RESULT_PACKAGE to "net.dinglisch.android.taskerm",
        "page" to null,
        "folder" to listOf("not", "text")
      )
    )!!
    assertEquals(
      "brulion://task?text=Zadzwoni%C4%87+do+mamy&remind=jutro+o+18&alarm=true&priority=2&line=12",
      uri
    )
    assertEquals("Zadzwonić do mamy", Automation.paramOf(uri, "text"))
  }

  @Test
  fun requestUriExtrasReplaceTheAddresssOwnParameters() {
    assertEquals(
      "brulion://capture?key=k&text=nowy+%C4%85%C4%99",
      Automation.requestUri("brulion://capture?text=stary&key=k", extras("text" to "nowy ąę"))
    )
    assertEquals(
      "brulion://open?page=Dom&vault=Praca",
      Automation.requestUri("brulion://open?notebook=Prywatny&page=Dom", extras("vault" to "Praca"))
    )
  }

  @Test
  fun requestUriTakesSharedTextOnlyWithoutTextOrContent() {
    assertEquals(
      "brulion://capture?text=Udost%C4%99pnione",
      Automation.requestUri("brulion://capture", extras(SHARED_TEXT to "Udostępnione"))
    )
    assertEquals(
      "brulion://capture?text=Moje",
      Automation.requestUri("brulion://capture", extras("text" to "Moje", SHARED_TEXT to "Udostępnione"))
    )
    assertEquals(
      "brulion://capture?content=Moje",
      Automation.requestUri("brulion://capture", extras("content" to "Moje", SHARED_TEXT to "Udostępnione"))
    )
    // Shared text replaces a "text" already in the address when no text extra was given.
    assertEquals(
      "brulion://capture?text=Udost%C4%99pnione",
      Automation.requestUri("brulion://capture?text=stary", extras(SHARED_TEXT to "Udostępnione"))
    )
  }

  @Test
  fun requestUriRefusesAddressesOverTheLimit() {
    val limit = Automation.MAX_URI_CHARS
    val head = "brulion://capture?text="
    val exact = head + "a".repeat(limit - head.length)
    assertEquals(limit, exact.length)
    assertEquals(exact, Automation.requestUri(exact, null))
    assertNull(Automation.requestUri(exact + "a", null))
    // Surrounding blanks do not count against the limit.
    assertEquals(exact, Automation.requestUri("  $exact  ", null))
    // Within the limit as given, over it once the extras are added.
    val base = "brulion://capture"
    val fits = "a".repeat(limit - base.length - "?text=".length)
    assertEquals(base + "?text=" + fits, Automation.requestUri(base, extras("text" to fits)))
    assertNull(Automation.requestUri(base, extras("text" to fits + "a")))
    // Encoding counts: one "ż" is six characters once encoded.
    val polish = "ż".repeat((limit - base.length - "?text=".length) / 6 + 1)
    assertNull(Automation.requestUri(base, extras("text" to polish)))
    assertTrue(Automation.requestUri(base, extras("text" to polish.drop(1)))!!.length <= limit)
  }

  private companion object {
    const val SHARED_TEXT = "android.intent.extra.TEXT"
  }
}
