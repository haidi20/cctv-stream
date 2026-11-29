package id.warung.monitor.engine

import id.warung.monitor.di.EngineLoadDiagnostics
import java.io.File

/**
 * Appends one redacted line per failed native load.
 *
 * The file lives in the same app-private `logs/` directory `core-ffi` writes
 * to, so one support bundle holds both halves of the story: the Rust log and
 * the reason Kotlin never reached Rust. Only the throwable class name is
 * written; no message, ABI string, or path can leak a credential or a device
 * layout (`docs/kotlin-rust-gaps.md` G-06).
 *
 * Best effort: a read-only or full disk loses the line, never the app.
 */
class EngineLoadLog(
    private val directory: File,
) : EngineLoadDiagnostics {

    override fun record(failureClass: String) {
        runCatching {
            if (!directory.isDirectory) directory.mkdirs()
            File(directory, FILE_NAME).appendText(
                "{\"event\":\"engine_load_failed\",\"error\":\"$failureClass\"}\n",
            )
        }
    }

    companion object {
        /** Distinct from the Rust log names so rotation never overwrites it. */
        const val FILE_NAME: String = "engine-kotlin.log"
    }
}