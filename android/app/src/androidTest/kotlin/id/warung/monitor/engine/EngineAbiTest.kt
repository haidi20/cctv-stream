package id.warung.monitor.engine

import id.warung.monitor.core.Engine
import id.warung.monitor.core.EngineException
import id.warung.monitor.core.StreamStatus
import id.warung.monitor.core.TableStatus
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

/**
 * Proves the shipped `libcore_ffi.so` and the generated UniFFI bindings agree.
 *
 * Every other Android test fakes `EngineInterface`, so a stale `.so`, a bumped
 * UniFFI contract version, a renamed JSON field, or an error variant that no
 * longer marshals would only surface at runtime on a phone. This suite loads
 * the real native library and drives the same calls the app makes while it is
 * *stopped* - which is the state the polygon mapping screen writes in - so it
 * needs no model, no ONNX runtime, no camera, and no Android permission.
 *
 * The JSON is the canonical `contracts/fixtures/valid/meja-mock.json` that
 * `ContractSchemaTest` validates on the Kotlin side and that
 * `core-ffi/tests/kotlin_contract.rs` feeds to the Rust parser.
 */
class EngineAbiTest {

    @Test
    fun the_canonical_fixture_installs_as_unknown_tables() {
        val engine = engineOrFail()
        try {
            engine.setTables(FIXTURE)

            val tables = engine.tables()
            assertEquals(1, tables.size)
            assertEquals("meja-mock", tables[0].tableId)
            assertEquals("Meja Mock", tables[0].label)
            assertEquals(
                "a map with no frame behind it must never report available",
                TableStatus.UNKNOWN,
                tables[0].status,
            )
            assertEquals(0u, tables[0].personsInRegion)
            assertEquals(0.0f, tables[0].confidence, 0.0f)

            val health = engine.health()
            assertEquals(StreamStatus.IDLE, health.stream)
            assertEquals(1u, health.tables)
            assertEquals(1u, health.tablesUnknown)
            assertEquals(0u, health.tablesAvailable)
            assertEquals(0u, health.tablesOccupied)
            assertEquals("", health.cameraId)
            assertEquals(0UL, health.framesIn)
            assertTrue(
                "the overlay must start empty, not with a stale box",
                engine.lastDetections().isEmpty(),
            )
        } finally {
            engine.close()
        }
    }

    @Test
    fun a_frame_before_start_is_refused_with_not_running() {
        val engine = engineOrFail()
        try {
            engine.setTables(FIXTURE)

            try {
                engine.pushFrame(2u, 2u, ByteArray(12))
                fail("pushFrame on a stopped engine must not be accepted")
            } catch (expected: EngineException) {
                assertTrue(
                    "a refused frame must map to NotRunning, got $expected",
                    expected is EngineException.NotRunning,
                )
            }

            try {
                engine.reportStreamError(StreamStatus.UNREACHABLE)
                fail("a stopped engine cannot report a camera failure")
            } catch (expected: EngineException) {
                assertTrue(
                    "a refused error report must map to NotRunning, got $expected",
                    expected is EngineException.NotRunning,
                )
            }

            val health = engine.health()
            assertEquals(0UL, health.framesIn)
            assertEquals(
                "a refused frame must leave every table unknown",
                1u,
                health.tablesUnknown,
            )
            assertEquals(0u, health.tablesAvailable)
        } finally {
            engine.close()
        }
    }

    @Test
    fun a_rejected_map_keeps_the_saved_map_and_stop_is_idempotent() {
        val engine = engineOrFail()
        try {
            engine.setTables(FIXTURE)

            try {
                engine.setTables("{\"version\":2,\"tables\":[")
                fail("truncated JSON must be rejected")
            } catch (expected: EngineException.Tables) {
                assertTrue(expected.reason.isNotEmpty())
            }

            assertEquals(
                "a rejected map must not wipe the map the user already saved",
                1,
                engine.tables().size,
            )

            engine.stop()
            engine.stop()

            val health = engine.health()
            assertEquals(StreamStatus.IDLE, health.stream)
            assertEquals(1u, health.tables)
            assertEquals(0u, health.tablesAvailable)
        } finally {
            engine.close()
        }
    }

    private fun engineOrFail(): Engine = try {
        Engine()
    } catch (error: UnsatisfiedLinkError) {
        fail("libcore_ffi.so could not be loaded: ${error.message}")
        throw error
    }

    private companion object {
        /** Copy of `contracts/fixtures/valid/meja-mock.json`. */
        const val FIXTURE = """
            {
              "version": 2,
              "video": {
                "width": 1280,
                "height": 720,
                "aspect_ratio": "16:9"
              },
              "tables": [
                {
                  "id": "meja-mock",
                  "label": "Meja Mock",
                  "polygon": [
                    { "x": 0.2, "y": 0.2 },
                    { "x": 0.4, "y": 0.2 },
                    { "x": 0.4, "y": 0.4 },
                    { "x": 0.2, "y": 0.4 }
                  ]
                }
              ]
            }
        """
    }
}
