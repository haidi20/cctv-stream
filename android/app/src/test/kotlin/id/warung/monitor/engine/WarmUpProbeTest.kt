package id.warung.monitor.engine

import id.warung.monitor.core.model.TableConfigDecodeResult
import id.warung.monitor.core.model.TableConfigJson
import id.warung.monitor.feature.onboarding.domain.DeviceErrorCode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Host-level contract for the native warm-up: the probe table must pass the
 * same v2 codec the engine applies at `start`, and a missing model must never
 * be reported as a generic success.
 */
class WarmUpProbeTest {

    @Test
    fun the_probe_table_round_trips_through_the_engine_codec() {
        val decoded = TableConfigJson.decode(WarmUpProbe.tablesJson())

        assertTrue(decoded is TableConfigDecodeResult.Success)
        val set = (decoded as TableConfigDecodeResult.Success).config
        assertEquals(1, set.tables.size)
        assertEquals(WarmUpProbe.FRAME_WIDTH, set.frame.width)
        assertEquals(WarmUpProbe.FRAME_HEIGHT, set.frame.height)
    }

    @Test
    fun the_probe_camera_id_is_accepted_by_the_ffi_alphabet() {
        assertTrue(WarmUpProbe.CAMERA_ID.matches(Regex("[A-Za-z0-9._-]{1,64}")))
    }

    @Test
    fun a_missing_model_maps_to_the_missing_code() {
        assertEquals(
            DeviceErrorCode.MODEL_MISSING,
            WarmUpProbe.modelErrorCode("model file not found at /data/app"),
        )
        assertEquals(
            DeviceErrorCode.MODEL_MISSING,
            WarmUpProbe.modelErrorCode("Model asset missing"),
        )
    }

    @Test
    fun a_checksum_mismatch_is_not_reported_as_missing() {
        assertEquals(
            DeviceErrorCode.MODEL_CHECKSUM,
            WarmUpProbe.modelErrorCode("checksum mismatch for model"),
        )
    }

    @Test
    fun an_unknown_native_failure_falls_back_to_onnx_init() {
        assertEquals(
            DeviceErrorCode.ONNX_INIT,
            WarmUpProbe.modelErrorCode("failed to create session"),
        )
    }

    @Test
    fun the_probe_frame_matches_the_declared_geometry() {
        assertEquals(
            WarmUpProbe.FRAME_WIDTH * WarmUpProbe.FRAME_HEIGHT * 3,
            WarmUpProbe.rgbFrame().size,
        )
    }

    @Test
    fun the_probe_rate_keeps_every_sample_due() {
        val slotMs = 1_000.0 / WarmUpProbe.WARMUP_INFERENCE_FPS

        assertTrue(
            "a gap shorter than the slot would be dropped by the Rust sampler",
            WarmUpProbe.SAMPLE_GAP_MS >= slotMs,
        )
    }

    @Test
    fun an_unsampled_health_reports_no_latency() {
        assertEquals(null, WarmUpProbe.measuredP95(framesSampled = 0uL, p95Ms = 0uL))
        assertEquals(null, WarmUpProbe.measuredP95(framesSampled = 6uL, p95Ms = 0uL))
    }

    @Test
    fun a_sampled_health_reports_its_p95_in_milliseconds() {
        assertEquals(296L, WarmUpProbe.measuredP95(framesSampled = 6uL, p95Ms = 296uL))
    }
}
