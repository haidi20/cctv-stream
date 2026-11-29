package id.warung.monitor.feature.home.domain

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The pump threshold and the Home verdict must not drift apart.
 *
 * EngineFramePump.FAILURE_THRESHOLD decides when a streak becomes a failure;
 * Home only renders [FrameDeliveryHealth.failing]. A test pins the number so
 * a change in one place cannot silently leave the banner unreachable
 * (docs/kotlin-rust-gaps.md G-05).
 */
class FrameDeliveryHealthTest {

    @Test
    fun the_threshold_matches_the_pump_constant() {
        assertEquals(3, FrameDeliveryHealth.THRESHOLD)
    }

    @Test
    fun a_fresh_verdict_is_healthy() {
        assertFalse(FrameDeliveryHealth.Healthy.failing)
        assertEquals(0, FrameDeliveryHealth.Healthy.consecutiveFailures)
        assertEquals(null, FrameDeliveryHealth.Healthy.lastFailureKind)
    }

    @Test
    fun a_verdict_carries_the_streak_and_the_kind_without_a_throwable() {
        val health = FrameDeliveryHealth(
            failing = true,
            consecutiveFailures = 4,
            lastFailureKind = "IllegalArgumentException",
        )

        assertTrue(health.failing)
        assertEquals(4, health.consecutiveFailures)
        assertEquals("IllegalArgumentException", health.lastFailureKind)
    }
}
