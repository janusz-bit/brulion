// Brulion — offline-first Markdown notes. SPDX-License-Identifier: MIT

package io.github.januszbit.brulion.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.fail
import org.junit.Test

class AgentServiceTest {
  private fun work(change: AgentServiceArgs.() -> Unit): AgentService.Work? =
    AgentService.workFor(AgentServiceArgs().apply(change), "Agent AI odpowiada…", "Zatrzymaj")

  @Test
  fun notificationHasTheAppsWordsAndStopButton() {
    val shown =
      work {
        active = true
        title = "Agenci AI przy pracy: 2"
        body = "Analiza żółć · Malina żółta"
        stop = "Zatrzymaj wszystkie"
        count = 2
      }
    assertEquals(
      AgentService.Work("Agenci AI przy pracy: 2", "Analiza żółć · Malina żółta", "Zatrzymaj wszystkie", false),
      shown
    )
  }

  @Test
  fun notificationKeepsAStopButtonWithoutWordsFromTheApp() {
    assertEquals(AgentService.Work("Agent AI odpowiada…", "", "Zatrzymaj", false), work { active = true })
    assertEquals("Zatrzymaj", work { active = true; stop = " " }?.stop)
  }

  @Test
  fun inactiveArgumentsEndTheService() {
    assertNull(work { active = false; title = "Agent"; stop = "Zatrzymaj" })
  }

  @Test
  fun stopIsHandedToTheAppWhichEndsTheTurns() {
    var delivered = 0
    val step =
      AgentService.onStopAction(AgentService.ACTION_STOP) {
        delivered++
        true
      }
    assertEquals(AgentService.StopStep.WAIT_FOR_APP, step)
    assertEquals(1, delivered)
  }

  @Test
  fun stopEndsTheServiceAtOnceWhenNoPageListens() {
    assertEquals(AgentService.StopStep.END_NOW, AgentService.onStopAction(AgentService.ACTION_STOP) { false })
  }

  @Test
  fun otherBroadcastsStopNothing() {
    for (action in listOf(null, "", "io.github.januszbit.brulion.action.FIRE")) {
      val step =
        AgentService.onStopAction(action) {
          fail("delivered $action")
          true
        }
      assertEquals(AgentService.StopStep.IGNORE, step)
    }
  }
}
