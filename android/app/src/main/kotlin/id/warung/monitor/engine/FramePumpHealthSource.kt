package id.warung.monitor.engine

import id.warung.monitor.feature.home.domain.FrameDeliveryHealth
import id.warung.monitor.feature.home.domain.FrameDeliveryHealthSource
import javax.inject.Inject
import javax.inject.Singleton
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map

/**
 * Maps the frame pump state to the verdict Home renders.
 *
 * Only three values cross the seam: failing, the streak length, and the
 * failing class name. The throwable itself stays inside the pump, so no frame
 * buffer or message text can reach the UI or a log
 * (docs/kotlin-rust-gaps.md G-05).
 */
@Singleton
class FramePumpHealthSource @Inject constructor(
    private val pump: EngineFramePump,
) : FrameDeliveryHealthSource {

    override fun health(): Flow<FrameDeliveryHealth> =
        pump.state
            .map { state ->
                FrameDeliveryHealth(
                    failing = state.status == EngineFramePumpStatus.Failing,
                    consecutiveFailures = state.consecutiveFailures,
                    lastFailureKind = state.lastFailureKind,
                )
            }
            .distinctUntilChanged()
}
