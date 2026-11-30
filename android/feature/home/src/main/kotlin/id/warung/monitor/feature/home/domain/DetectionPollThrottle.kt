package id.warung.monitor.feature.home.domain

/**
 * Whether the box poll should slow down to protect the device.
 *
 * The overlay runs four times a second while the stream is live. That is the
 * right cadence on a cool phone, but a phone reporting severe heat or very
 * little free RAM needs those cycles for inference
 * (`docs/detection-quality-todo.md` Q-02). This seam keeps the platform reads
 * (`PowerManager`, `ActivityManager`) out of the feature module: the app
 * supplies an implementation backed by the same readings the frame pump uses,
 * and a JVM test supplies a value.
 *
 * Called once per overlay tick, so implementations must be cheap and must not
 * throw; a failed reading is "not throttled" rather than a stalled overlay.
 */
fun interface DetectionPollThrottle {
    fun isThrottled(): Boolean

    companion object {
        /** Never slows down; the default for tests and for previews. */
        val Never: DetectionPollThrottle = DetectionPollThrottle { false }
    }
}
