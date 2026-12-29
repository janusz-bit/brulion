package io.github.januszbit.brulion.mobile

import java.time.Instant
import java.time.LocalDate

internal object JvmSystemBrulionClock : BrulionClock {
    override fun todayIso(): String = LocalDate.now().toString()
    override fun nowEpochSec(): Long = Instant.now().epochSecond
}
