package dev.ccswitch.jetbrains.plugin

import com.intellij.openapi.Disposable
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.components.Service
import com.intellij.openapi.components.service
import com.intellij.util.concurrency.AppExecutorUtil
import com.intellij.util.messages.Topic
import dev.ccswitch.jetbrains.core.Backend
import dev.ccswitch.jetbrains.core.Snapshot
import dev.ccswitch.jetbrains.core.createBackend
import java.util.concurrent.ScheduledFuture
import java.util.concurrent.TimeUnit

/** Published on the application bus after every refresh. */
fun interface SnapshotListener {
    fun updated(snapshot: Snapshot)

    companion object {
        @JvmField
        val TOPIC = Topic.create("CC Switch snapshot", SnapshotListener::class.java)
    }
}

/**
 * Polls CC Switch in the background (never on the EDT) and keeps the latest
 * [Snapshot] for the status bar widgets of all open projects.
 */
@Service(Service.Level.APP)
class CcSwitchService : Disposable {
    @Volatile
    var snapshot: Snapshot? = null
        private set

    private var scheduled: ScheduledFuture<*>? = null

    /** A fresh backend per use, so a restarted app (new token) is picked up. */
    fun backend(): Backend {
        val s = CcSwitchSettings.get().state
        return createBackend(s.dataDir, s.cliPath)
    }

    /** Blocking; call from a background thread. */
    fun refreshNow(): Snapshot {
        val settings = CcSwitchSettings.get()
        val next = Snapshot.load(backend(), settings.appIds, settings.state.showSpend)
        snapshot = next
        ApplicationManager.getApplication().messageBus.syncPublisher(SnapshotListener.TOPIC).updated(next)
        return next
    }

    fun refreshAsync() {
        ApplicationManager.getApplication().executeOnPooledThread { runCatching { refreshNow() } }
    }

    /** (Re)starts polling with the configured interval. */
    @Synchronized
    fun schedule() {
        scheduled?.cancel(false)
        val seconds = CcSwitchSettings.get().state.refreshSeconds.coerceIn(5, 3600).toLong()
        scheduled = AppExecutorUtil.getAppScheduledExecutorService()
            .scheduleWithFixedDelay({ runCatching { refreshNow() } }, 0, seconds, TimeUnit.SECONDS)
    }

    @Synchronized
    fun ensureScheduled() {
        if (scheduled == null) schedule()
    }

    @Synchronized
    override fun dispose() {
        scheduled?.cancel(false)
        scheduled = null
    }

    companion object {
        fun get(): CcSwitchService = service()
    }
}
