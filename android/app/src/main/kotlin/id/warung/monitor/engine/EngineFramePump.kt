package id.warung.monitor.engine

import android.graphics.Bitmap
import android.os.Process
import android.os.SystemClock
import android.view.TextureView
import id.warung.monitor.core.TableEvent
import id.warung.monitor.data.TableEventRecorder
import id.warung.monitor.di.EngineProvider
import java.util.concurrent.Executors
import javax.inject.Inject
import javax.inject.Singleton
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withContext
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/**
 * Feeds the Rust engine at 2 FPS while a preview texture is visible.
 *
 * The engine remains the owner of inference, polygons, and debounce. A missing
 * model, a stopped session, or a detached texture simply skips the tick; no
 * exception is logged with frame data or credentials.
 *
 * Inference is CPU-bound and can take tens of milliseconds per frame. On a
 * low-end phone that must not compete with the app the user switches to, so
 * every FFI call (`health()` and `pushFrame`) runs on one dedicated worker
 * thread at [Process.THREAD_PRIORITY_BACKGROUND] instead of the shared
 * `Dispatchers.Default` pool. The thread is owned by this process-lifetime
 * singleton, is a daemon, and is never shut down: at most one thread exists no
 * matter how often the preview is opened.
 *
 * Only the texture read stays on the caller's thread (Main, via
 * `LaunchedEffect`): [TextureView]-derived state is main-thread owned. Reading
 * `health()` there instead would put a lock wait straight on the UI thread -
 * Rust takes the same state lock while it fingerprints a frame - so the two
 * engine calls are hop boundaries.
 */
@Singleton
class EngineFramePump(
    private val engineProvider: EngineProvider,
    private val cadence: InferenceCadence,
    private val loadSource: DeviceLoadSource,
    private val budget: InferenceBudget,
    private val onTableEvents: (List<TableEvent>) -> Unit = {},
) {

    /**
     * Production wiring: every transition `pushFrame` returns is handed to the
     * recorder.
     *
     * The listener still delivers the same transitions, and the recorder
     * collapses the duplicate on Rust's monotonic `since_ms`. Keeping both
     * means a failed `subscribe` no longer silently drops events; keeping the
     * listener means events still arrive while no preview is open.
     */
    @Inject
    constructor(
        engineProvider: EngineProvider,
        cadence: InferenceCadence,
        loadSource: DeviceLoadSource,
        budget: InferenceBudget,
        recorder: TableEventRecorder,
    ) : this(
        engineProvider = engineProvider,
        cadence = cadence,
        loadSource = loadSource,
        budget = budget,
        onTableEvents = { events -> recorder.recordObserved(events) },
    )

    private var inferenceDispatcher: CoroutineDispatcher = dedicatedDispatcher()

    /**
     * Swaps the inference dispatcher for a deterministic one.
     *
     * Production never calls this: the dedicated background thread is the
     * contract. Pacing tests install a virtual-time dispatcher so their tick
     * counts stay deterministic; the real thread (and the hop off Main) is
     * covered by `the_health_snapshot_is_read_off_the_main_thread` and
     * `inference_runs_on_a_dedicated_named_thread`, which use the default.
     */
    internal fun useDispatcherForTest(dispatcher: CoroutineDispatcher): EngineFramePump = apply {
        inferenceDispatcher = dispatcher
    }

    private val buffers = PackedFrameBuffers()
    private val failureMutex = Mutex()
    private val _state = MutableStateFlow(EngineFramePumpState())
    val state: StateFlow<EngineFramePumpState> = _state.asStateFlow()
    private var lastSentFps: Double? = null

    /**
     * Replaces the native engine for host tests.
     *
     * `EngineProvider.engineOrNull()` can only hand back the generated UniFFI
     * class, which cannot exist in the JVM. A fake engine through this seam
     * lets the loop test prove the full path - cadence decision, setter call,
     * published state - instead of testing `syncFpsToEngine` in isolation.
     */
    private var engineOverrideForTest: id.warung.monitor.core.EngineInterface? = null

    internal fun useEngineForTest(engine: id.warung.monitor.core.EngineInterface): EngineFramePump = apply {
        engineOverrideForTest = engine
    }

    /** Records one frame that could not be captured or delivered to Rust. */
    internal suspend fun noteFrameDeliveryFailure(error: Throwable) {
        val name = error.javaClass.simpleName
        failureMutex.withLock {
            val count = _state.value.consecutiveFailures + 1
            _state.value = _state.value.copy(
                consecutiveFailures = count,
                status = if (count >= FAILURE_THRESHOLD) EngineFramePumpStatus.Failing else EngineFramePumpStatus.Idle,
                lastFailureKind = name,
            )
        }
    }

    /** Clears the failure streak after a frame reaches Rust. */
    internal suspend fun noteFrameDeliverySuccess() {
        failureMutex.withLock {
            // Keep `throttled`: it describes the cadence, not the delivery
            // streak, and the next tick is half an interval away.
            _state.value = _state.value.copy(
                status = EngineFramePumpStatus.Idle,
                consecutiveFailures = 0,
                lastFailureKind = null,
            )
        }
    }

    /**
     * @param keepRunning polled every tick; returning `false` ends the loop.
     *   The preview passes `PreviewState.Playing`, so a frozen last frame is
     *   never mistaken for a live camera by the engine.
     */
    suspend fun run(
        cameraId: String,
        textureProvider: () -> TextureView?,
        keepRunning: () -> Boolean = { true },
    ) {
        // Owned by this loop and only touched on Main, so one bitmap serves the
        // whole session instead of a fresh ~0.9 MB allocation every tick.
        var buffer: Bitmap? = null
        lastSentFps = null
        while (currentCoroutineContext().isActive) {
            val started = SystemClock.elapsedRealtime()
            if (!keepRunning()) return
            // Every path inside `tick` returns promptly; the wait is applied
            // once at the loop boundary so a failed capture can never turn
            // this into a busy spin.
            val delayMs = tick(cameraId, textureProvider, buffer).let { result ->
                buffer = result.bitmap
                result.delayMs
            }
            val work = SystemClock.elapsedRealtime() - started
            delay(cadence.paceDelayMillis(delayMs, work))
        }
    }

    private data class TickResult(val bitmap: Bitmap?, val delayMs: Long)

    /**
     * One capture/inference pass. Returns the bitmap the next tick may reuse
     * and the delay until the next tick.
     *
     * A missing engine, a stale session, an unavailable texture, or a failed
     * copy simply ends this pass; the caller still waits for the interval.
     */
    private suspend fun tick(
        cameraId: String,
        textureProvider: () -> TextureView?,
        buffer: Bitmap?,
    ): TickResult {
        val engine = engineOffMain()
        val thermalStatus = runCatching { loadSource.thermalStatus() }.getOrNull()
        val availableRamMb = runCatching { loadSource.availableRamMb() }.getOrNull()
        val desiredFps = cadence.effectiveFps(thermalStatus, availableRamMb, budget.requestedFps())
        val throttledNow = cadence.isThrottled(thermalStatus, availableRamMb)
        val delayMs = cadence.delayMillis(thermalStatus, availableRamMb, budget.requestedFps())
        if (engine == null) {
            publishState(throttledNow, desiredFps)
            return TickResult(buffer, delayMs)
        }
        val health = healthOffMain(engine)
        if (health == null || health.cameraId != cameraId || !health.modelReady) {
            publishState(throttledNow, desiredFps)
            return TickResult(buffer, delayMs)
        }
        syncFpsToEngine(engine, desiredFps)
        val texture = textureProvider()
        if (texture == null) {
            publishState(throttledNow, desiredFps)
            return TickResult(buffer, delayMs)
        }
        val captured = try {
            VideoCaptures.captureInto(texture, buffer, MAX_FRAME_WIDTH)
        } catch (error: CancellationException) {
            throw error
        } catch (error: Throwable) {
            noteFrameDeliveryFailure(error)
            publishState(throttledNow, desiredFps)
            return TickResult(buffer, delayMs)
        }
        val bitmap = captured
        if (bitmap == null) {
            publishState(throttledNow, desiredFps)
            return TickResult(buffer, delayMs)
        }
        try {
            pushFrameOffMain(engine, bitmap)
            noteFrameDeliverySuccess()
            publishState(throttledNow, desiredFps)
        } catch (error: CancellationException) {
            throw error
        } catch (error: Throwable) {
            noteFrameDeliveryFailure(error)
            publishState(throttledNow, desiredFps)
        }
        return TickResult(bitmap, delayMs)
    }

    internal suspend fun syncFpsToEngine(
        engine: id.warung.monitor.core.EngineInterface,
        desiredFps: Double,
    ) {
        if (lastSentFps == desiredFps) return
        withContext(inferenceDispatcher) {
            try {
                engine.setInferenceFps(desiredFps)
                lastSentFps = desiredFps
            } catch (_: Throwable) {
                // Best effort; next tick will retry.
            }
        }
    }

    private fun publishState(throttledNow: Boolean, desiredFps: Double) {
        val current = _state.value
        if (current.throttled == throttledNow && current.lastFps == desiredFps) return
        _state.value = current.copy(throttled = throttledNow, lastFps = desiredFps)
    }

    /**
     * Engine handle read on the inference thread.
     *
     * `EngineProvider.engineOrNull()` dlopens `libcore_ffi.so` through JNA on
     * first use, which is disk I/O and must not land on Main. Returns `null`
     * when the native library is missing, exactly like the provider.
     */
    internal suspend fun engineOffMain(): id.warung.monitor.core.EngineInterface? =
        withContext(inferenceDispatcher) { engineOverrideForTest ?: engineProvider.engineOrNull() }

    /**
     * One health snapshot read on the inference thread.
     *
     * `null` means "no reading now": a `stop` racing a tick throws a normal FFI
     * error and the next session starts cleanly. [CancellationException] is
     * never swallowed, so cancelling the preview really ends the loop.
     */
    internal suspend fun healthOffMain(
        engine: id.warung.monitor.core.EngineInterface,
    ): id.warung.monitor.core.EngineHealth? = withContext(inferenceDispatcher) {
        try {
            engine.health()
        } catch (error: CancellationException) {
            throw error
        } catch (_: Throwable) {
            null
        }
    }

    /**
     * Packs and hands one frame to Rust on the dedicated inference thread.
     *
     * `run` is called from `LaunchedEffect`, which runs on Main. The packing
     * and the synchronous FFI call both happen off Main, on a background
     * priority thread, and the IntArray/ByteArray are reused between frames so
     * a 640-wide frame no longer dirties the heap every tick. UniFFI copies
     * `rgb` into Rust, so the shared array is not touched again after this
     * block; an in-flight call cannot be interrupted, it simply finishes and
     * the caller observes cancellation on the next suspension.
     */
    internal suspend fun pushFrameOffMain(
        engine: id.warung.monitor.core.EngineInterface,
        bitmap: Bitmap,
    ): List<TableEvent> {
        val observed = withContext(inferenceDispatcher) {
            val rgb = buffers.pack(bitmap)
            engine.pushFrame(
                bitmap.width.toUInt(),
                bitmap.height.toUInt(),
                rgb,
            )
        }
        // Second, independent channel for transitions: `pushFrame` already
        // reported them, so a listener that never subscribed cannot cost an
        // event. A sink failure is not a delivery failure and must not stop
        // the pump.
        if (observed.isNotEmpty()) {
            runCatching { onTableEvents(observed) }
        }
        return observed
    }

    companion object {
        const val INTERVAL_MS: Long = InferenceCadence.NORMAL_DELAY_MS
        const val MAX_FRAME_WIDTH: Int = 640
        const val FAILURE_THRESHOLD: Int = 3
        internal const val INFERENCE_THREAD_NAME: String = "cctv-inference"

        /**
         * One daemon thread at background priority for every FFI call.
         *
         * Process-lifetime and never shut down: this singleton outlives every
         * preview, so creating the thread per session would leak it. A shared
         * `Dispatchers.Default` worker would instead compete with the app the
         * user opens next to monitoring.
         */
        private fun dedicatedDispatcher(): CoroutineDispatcher =
            Executors.newSingleThreadExecutor { runnable ->
                Thread({
                    Process.setThreadPriority(Process.THREAD_PRIORITY_BACKGROUND)
                    runnable.run()
                }, INFERENCE_THREAD_NAME).apply { isDaemon = true }
            }.asCoroutineDispatcher()
    }
}

enum class EngineFramePumpStatus { Idle, Failing }

data class EngineFramePumpState(
    val status: EngineFramePumpStatus = EngineFramePumpStatus.Idle,
    val consecutiveFailures: Int = 0,
    val lastFailureKind: String? = null,
    /**
     * True while the cadence runs at half the requested rate.
     *
     * Set from `SEVERE` heat or free RAM below 150 MB. While this is true the
     * pump captures half as often, so `frames_in` falls. Rust's
     * `frames_dropped` does not rise from throttling: it only counts frames
     * that arrived faster than the sampler. A throttled soak therefore shows a
     * lower rate, not a leak.
     */
    val throttled: Boolean = false,
    /** Last effective FPS reported to Rust. */
    val lastFps: Double? = null,
)

/**
 * RGB888 packing buffers reused across frames.
 *
 * Owned by [EngineFramePump] and touched only from its single inference thread,
 * so no locking is needed. Buffers are reallocated only when the captured
 * frame size changes, which on a fixed stream happens at most once.
 */
internal class PackedFrameBuffers {

    private var pixels = IntArray(0)
    private var rgb = ByteArray(0)

    /**
     * Returns the shared payload buffer for [bitmap].
     *
     * The array is only valid until the next call with a different frame, which
     * is safe here because the caller hands it straight to UniFFI and UniFFI
     * copies it into Rust before returning.
     */
    fun pack(bitmap: Bitmap): ByteArray {
        val needed = bitmap.width * bitmap.height
        if (pixels.size != needed) {
            pixels = IntArray(needed)
            rgb = ByteArray(needed * 3)
        }
        bitmap.getPixels(pixels, 0, bitmap.width, 0, 0, bitmap.width, bitmap.height)
        Rgb888.packInto(pixels, rgb)
        return rgb
    }
}
