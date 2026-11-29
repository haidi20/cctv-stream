package id.warung.monitor.engine

import id.warung.monitor.di.EngineLoadDiagnostics
import id.warung.monitor.di.EngineProvider
import id.warung.monitor.di.InstallStamp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * A native load failure must be diagnosable, and must heal by itself after a
 * new APK instead of keeping the engine `Unavailable` for the whole process
 * (`docs/kotlin-rust-gaps.md` G-06).
 */
class EngineProviderRetryTest {

    @Test
    fun a_reset_allows_one_more_load_attempt_after_an_abi_failure() {
        val provider = EngineProvider(installStamp = InstallStamp { null }, diagnostics = EngineLoadDiagnostics { })
        var attempts = 0
        provider.loaderForTest = {
            attempts += 1
            if (attempts == 1) throw UnsatisfiedLinkError("wrong ABI")
            it.invoke()
        }

        assertNull("first load must not fabricate an engine", provider.engineOrNull())
        assertNull("without a reset the failure stays cached", provider.engineOrNull())
        assertEquals("failure must stay cached until reset", 1, attempts)

        provider.resetForRetry()
        assertNull("no .so exists in the JVM, so the retry is also null", provider.engineOrNull())
        assertEquals("a retry must reach the loader", 2, attempts)
        assertTrue(
            "the error class is the only safe diagnostic on device",
            provider.lastLoadErrorForTest in setOf("UnsatisfiedLinkError", "NoClassDefFoundError"),
        )
    }

    @Test
    fun a_new_install_retries_a_cached_failure_without_an_explicit_reset() {
        var stamp = "42:1000"
        var attempts = 0
        val provider = EngineProvider(installStamp = InstallStamp { stamp }, diagnostics = EngineLoadDiagnostics { })
        provider.loaderForTest = {
            attempts += 1
            throw UnsatisfiedLinkError("partial update")
        }

        assertNull(provider.engineOrNull())
        assertEquals(1, attempts)

        stamp = "43:2000"
        assertNull("a new APK must reach the loader again", provider.engineOrNull())
        assertEquals(2, attempts)
    }

    @Test
    fun the_same_install_keeps_the_cached_failure() {
        var attempts = 0
        val provider = EngineProvider(installStamp = InstallStamp { "42:1000" }, diagnostics = EngineLoadDiagnostics { })
        provider.loaderForTest = {
            attempts += 1
            throw UnsatisfiedLinkError("same install")
        }

        repeat(3) { assertNull(provider.engineOrNull()) }

        assertEquals("one failing dlopen per install, not per call", 1, attempts)
    }

    @Test
    fun a_failed_load_records_only_the_error_class() {
        val recorded = mutableListOf<String>()
        val provider = EngineProvider(
            installStamp = InstallStamp { null },
            diagnostics = EngineLoadDiagnostics { recorded += it },
        )
        provider.loaderForTest = { throw UnsatisfiedLinkError("secret-ish detail") }

        provider.engineOrNull()

        assertEquals(listOf("UnsatisfiedLinkError"), recorded)
        assertTrue(
            "the message must never reach the diagnostic",
            recorded.none { it.contains("secret") },
        )
    }

    @Test
    fun a_reset_clears_the_recorded_failure_class() {
        val provider = EngineProvider(installStamp = InstallStamp { "42:1000" }, diagnostics = EngineLoadDiagnostics { })
        provider.loaderForTest = { throw UnsatisfiedLinkError("first") }

        assertNull(provider.engineOrNull())
        assertEquals("UnsatisfiedLinkError", provider.lastLoadErrorForTest)

        provider.resetForRetry()

        assertNull("a reset must drop the stale class", provider.lastLoadErrorForTest)
    }
}