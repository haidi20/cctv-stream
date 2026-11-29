package id.warung.monitor.di

import id.warung.monitor.core.Engine

/**
 * Identifies the installed APK so a cached native-load failure can expire.
 *
 * The value is `<versionCode>:<lastUpdateTime>`, the same stamp
 * `EngineAssetPaths` uses for the model, so one install is one identity on
 * both paths. `null` means the platform refused to answer; a failure then
 * stays cached, because a retry without evidence of a new install would only
 * repeat the same `dlopen`.
 */
fun interface InstallStamp {
    fun current(): String?
}

/**
 * Records one native-load failure for support.
 *
 * Only the throwable class name crosses this seam - never a message, a path,
 * or a credential. A missing implementation is legal and keeps the app silent
 * (`docs/kotlin-rust-gaps.md` G-06).
 */
fun interface EngineLoadDiagnostics {
    fun record(failureClass: String)
}

/**
 * Lazily creates the Rust engine.
 *
 * `Engine()` triggers JNA's `Native.register`, which throws
 * [UnsatisfiedLinkError] when `libcore_ffi.so` is missing. Creating it eagerly in
 * a Hilt provider would crash the app at launch; here the failure is contained
 * and every caller sees `null` instead. The failure class is kept as a
 * process-local diagnostic without any message text, ABI or path.
 *
 * A cached failure is tied to the [InstallStamp] it happened on. When the stamp
 * changes - a new APK, a new `lastUpdateTime` - the next call retries once by
 * itself, so a partial update heals without the user reinstalling. Before this,
 * `resetForRetry()` existed but nothing in production called it, so one bad
 * install kept the engine `Unavailable` for the life of the process
 * (`docs/kotlin-rust-gaps.md` G-06).
 *
 * Bound explicitly by `AppModule.provideEngineProvider`; the class itself carries no
 * `@Inject` because a secondary no-arg constructor would otherwise hide the primary
 * one from Dagger.
 */
class EngineProvider(
    private val installStamp: InstallStamp = InstallStamp { null },
    private val diagnostics: EngineLoadDiagnostics = EngineLoadDiagnostics { },
) {

    @Volatile
    private var engine: Engine? = null

    @Volatile
    private var failed = false

    /** Stamp of the install whose load failed; `null` when unknown. */
    @Volatile
    private var failedStamp: String? = null

    @Volatile
    var lastLoadErrorForTest: String? = null
        private set

    /** Seam for host tests; production uses the generated UniFFI constructor. */
    internal var loaderForTest: ((() -> Engine) -> Engine)? = null

    @Synchronized
    fun engineOrNull(): Engine? {
        engine?.let { return it }
        if (failed && !installChangedSinceFailure()) return null
        val makeEngine: () -> Engine = { loaderForTest?.invoke({ Engine() }) ?: Engine() }
        return try {
            makeEngine().also {
                engine = it
                failed = false
                failedStamp = null
                lastLoadErrorForTest = null
            }
        } catch (error: Throwable) {
            failed = true
            failedStamp = installStamp.current()
            val failureClass = error.javaClass.simpleName
            lastLoadErrorForTest = failureClass
            runCatching { diagnostics.record(failureClass) }
            null
        }
    }

    /**
     * True when a new APK or `filesDir` may fix a cached failure.
     *
     * `null` on either side means "cannot tell", and the failure stays cached:
     * a retry without new evidence would only repeat the same `dlopen`.
     */
    private fun installChangedSinceFailure(): Boolean {
        val recorded = failedStamp ?: return false
        val current = installStamp.current() ?: return false
        return current != recorded
    }

    /** Allows one more native load attempt after filesDir or ABI changed. */
    @Synchronized
    fun resetForRetry() {
        failed = false
        failedStamp = null
        lastLoadErrorForTest = null
    }
}