// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later

package io.github.januszbit.brulion.android

import android.app.job.JobParameters
import android.app.job.JobService
import java.util.concurrent.Executors

/**
 * Periodic JobScheduler service that re-arms stored reminders and refreshes home-screen widgets
 * while Brulion is in the background.
 */
class BackgroundCheckJob : JobService() {
  private val executor = Executors.newSingleThreadExecutor()

  override fun onStartJob(params: JobParameters): Boolean {
    if (executor.isShutdown) return false
    val app = applicationContext
    executor.execute {
      try {
        BackgroundCheck.runNow(app)
      } finally {
        jobFinished(params, false)
      }
    }
    return true
  }

  override fun onStopJob(params: JobParameters): Boolean = true

  override fun onDestroy() {
    executor.shutdownNow()
    super.onDestroy()
  }
}
