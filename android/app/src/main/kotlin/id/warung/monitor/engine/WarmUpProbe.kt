package id.warung.monitor.engine

import id.warung.monitor.core.model.MappingFrame
import id.warung.monitor.core.model.NormalizedPoint
import id.warung.monitor.core.model.PolygonValidation
import id.warung.monitor.core.model.PolygonValidator
import id.warung.monitor.core.model.TableConfig
import id.warung.monitor.core.model.TableConfigJson
import id.warung.monitor.core.model.TableConfigSet
import id.warung.monitor.core.model.TableId
import id.warung.monitor.core.model.TableLabel
import id.warung.monitor.feature.onboarding.domain.DeviceErrorCode

/**
 * Pure parts of the native warm-up, kept out of [RustEngineWarmUp] so they can
 * be verified on a host without a device or the shared library.
 *
 * The probe table exercises the same polygon rules and v2 codec the engine
 * enforces at `start`, so a schema drift fails a unit test instead of a device.
 */
object WarmUpProbe {

    /** Matches the supported camera-id alphabet; never shown to the user. */
    const val CAMERA_ID: String = "device-check"

    /**
     * Probe geometry: the same 640x360 the frame pump sends at 2 FPS.
     *
     * A 64x64 probe measured almost no preprocessing or resize work, so its
     * latency could not answer "does this phone fit a frame slot". At 640x360
     * the p95 is comparable with `docs/performance.md` section 6.3.
     */
    const val FRAME_WIDTH: Int = 640
    const val FRAME_HEIGHT: Int = 360

    /** Sampling interval for the probe; each pushed frame must be due. */
    const val WARMUP_INFERENCE_FPS: Double = 10.0

    /**
     * Pause between probe frames, above the 100 ms slot at
     * [WARMUP_INFERENCE_FPS] so the sampler never drops one.
     */
    const val SAMPLE_GAP_MS: Long = 150L

    /**
     * Six samples put p95 at the slowest observed frame, which is the number a
     * rate decision should see. More frames cost onboarding time without
     * changing that conservative reading.
     */
    const val SAMPLE_COUNT: Int = 6

    private val CORNERS = listOf(
        NormalizedPoint(0.1, 0.1),
        NormalizedPoint(0.9, 0.1),
        NormalizedPoint(0.9, 0.9),
        NormalizedPoint(0.1, 0.9),
    )

    /**
     * One valid table covering the frame; `Engine.start` rejects an empty set.
     */
    fun tablesJson(): String {
        val polygon = when (val result = PolygonValidator.validate(CORNERS)) {
            is PolygonValidation.Valid -> result.polygon
            is PolygonValidation.Invalid -> error("warm-up polygon rejected")
        }
        val config = TableConfigSet(
            frame = MappingFrame(FRAME_WIDTH, FRAME_HEIGHT, "16:9"),
            tables = listOf(
                TableConfig(
                    id = TableId("probe"),
                    label = TableLabel("Pemeriksaan"),
                    polygon = polygon,
                ),
            ),
        )
        return TableConfigJson.encode(config, prettyPrint = false)
    }

    /** Maps a native model failure to the code list in `device-compatibility.md`. */
    fun modelErrorCode(reason: String): String = when {
        reason.contains("checksum", ignoreCase = true) -> DeviceErrorCode.MODEL_CHECKSUM
        reason.contains("not found", ignoreCase = true) ||
            reason.contains("missing", ignoreCase = true) -> DeviceErrorCode.MODEL_MISSING
        else -> DeviceErrorCode.ONNX_INIT
    }

    /** One black RGB888 frame at the probe geometry. */
    fun rgbFrame(): ByteArray = ByteArray(FRAME_WIDTH * FRAME_HEIGHT * 3)

    /**
     * The p95 to persist, or null when nothing was sampled.
     *
     * Rust reports `0` for an empty window, which means "not measured"; storing
     * it as a latency would make the next session treat the phone as infinitely
     * fast. The sample count is checked too so a stale percentile from a
     * previous session can never be mistaken for this one.
     */
    fun measuredP95(framesSampled: ULong, p95Ms: ULong): Long? =
        p95Ms.takeIf { framesSampled > 0uL && it > 0uL }?.toLong()
}
