// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.Locale

class AppLanguageTest {
  /** SharedPreferences' role, in memory. */
  private class MemoryStore(var value: String? = null) : AppLanguage.Store {
    var writes = 0
    override fun read(): String? = value
    override fun write(language: String) {
      writes++
      value = language
    }
  }

  @Test
  fun normalizeKeepsTheThreeAppLanguagesWhateverTheirSpelling() {
    assertEquals("en", AppLanguage.normalize("en"))
    assertEquals("pl", AppLanguage.normalize("pl"))
    assertEquals("de", AppLanguage.normalize("de"))
    assertEquals("pl", AppLanguage.normalize(" PL "))
    assertEquals("pl", AppLanguage.normalize("pl-PL"))
    assertEquals("de", AppLanguage.normalize("de_AT"))
    assertEquals("en", AppLanguage.normalize("en-GB"))
  }

  @Test
  fun normalizeRefusesWhatIsNotAnAppLanguage() {
    for (raw in listOf(null, "", "   ", "fr", "ja", "system", "polski", "żółw", "p", "-pl", "pl-", "e n")) {
      assertNull(raw, AppLanguage.normalize(raw))
    }
  }

  @Test
  fun localeForTheAppLanguagesPicksTheirResourceFolders() {
    // values-pl, values-de and the English default values/.
    assertEquals("pl", AppLanguage.localeFor("pl")!!.language)
    assertEquals(Locale.GERMAN, AppLanguage.localeFor("de"))
    assertEquals(Locale.ENGLISH, AppLanguage.localeFor("en"))
    assertEquals(Locale.ENGLISH, AppLanguage.localeFor("en-US"))
  }

  @Test
  fun noLocaleWhenUnsetOrUnknownSoTheSystemLanguageStays() {
    // null keeps the phone's own configuration: Polish/German phones get values-pl/values-de,
    // every other language the English default.
    assertNull(AppLanguage.localeFor(null))
    assertNull(AppLanguage.localeFor(""))
    assertNull(AppLanguage.localeFor("fr"))
    assertNull(AppLanguage.localeFor("ja-JP"))
  }

  @Test
  fun rememberPersistsTheLanguageAndTellsWhetherItChanged() {
    val store = MemoryStore()
    assertNull(AppLanguage.load(store))

    assertTrue(AppLanguage.remember(store, "pl"))
    assertEquals("pl", store.value)
    assertEquals("pl", AppLanguage.load(store))

    // The same language again is no change and no write.
    assertFalse(AppLanguage.remember(store, "PL"))
    assertEquals(1, store.writes)

    assertTrue(AppLanguage.remember(store, "de"))
    assertEquals("de", AppLanguage.load(store))
    assertTrue(AppLanguage.remember(store, "en"))
    assertEquals("en", AppLanguage.load(store))
    assertEquals(3, store.writes)
  }

  @Test
  fun rememberIgnoresWhatIsNotAnAppLanguage() {
    val store = MemoryStore("de")
    for (raw in listOf(null, "", "fr", "Łódź")) {
      assertFalse(raw.toString(), AppLanguage.remember(store, raw))
    }
    assertEquals("de", AppLanguage.load(store))
    assertEquals(0, store.writes)
  }

  @Test
  fun loadIgnoresAStoredValueThatIsNotAnAppLanguage() {
    // A damaged or future value must not break notifications: the system language stays.
    assertNull(AppLanguage.load(MemoryStore("klingon")))
    assertNull(AppLanguage.localeFor(AppLanguage.load(MemoryStore("klingon"))))
    assertEquals("pl", AppLanguage.load(MemoryStore("pl-PL")))
  }
}
