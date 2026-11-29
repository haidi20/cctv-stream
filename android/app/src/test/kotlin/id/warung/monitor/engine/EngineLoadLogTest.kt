package id.warung.monitor.engine

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * The Kotlin half of a native-load failure must leave one line next to the
 * Rust log, and that line must carry the class name only
 * (`docs/kotlin-rust-gaps.md` G-06).
 */
class EngineLoadLogTest {

    @get:Rule
    val temporaryFolder = TemporaryFolder()

    @Test
    fun it_creates_the_log_directory_and_writes_one_line() {
        val directory = File(temporaryFolder.root, "logs")

        EngineLoadLog(directory).record("UnsatisfiedLinkError")

        val written = File(directory, EngineLoadLog.FILE_NAME).readText()
        assertEquals(1, written.lines().count { it.isNotBlank() })
        assertTrue(written.contains("\"event\":\"engine_load_failed\""))
        assertTrue(written.contains("\"error\":\"UnsatisfiedLinkError\""))
    }

    @Test
    fun two_failures_append_two_lines_instead_of_overwriting() {
        val directory = File(temporaryFolder.root, "logs")
        val log = EngineLoadLog(directory)

        log.record("UnsatisfiedLinkError")
        log.record("NoClassDefFoundError")

        val written = File(directory, EngineLoadLog.FILE_NAME).readText()
        assertEquals(2, written.lines().count { it.isNotBlank() })
    }

    @Test
    fun a_blocked_directory_never_throws() {
        val blocked = temporaryFolder.newFile("logs")

        EngineLoadLog(blocked).record("UnsatisfiedLinkError")

        assertTrue("the app must survive a log it cannot write", blocked.isFile)
    }
}