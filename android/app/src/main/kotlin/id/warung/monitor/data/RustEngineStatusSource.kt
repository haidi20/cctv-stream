package id.warung.monitor.data

import id.warung.monitor.core.Engine
import id.warung.monitor.core.EngineHealth
import id.warung.monitor.core.model.CameraProfile
import id.warung.monitor.core.model.CameraSource
import id.warung.monitor.di.EngineProvider
import id.warung.monitor.feature.home.domain.AnalysisScope
import id.warung.monitor.feature.home.domain.AnalysisStatus
import id.warung.monitor.feature.home.domain.AnalysisTable
import id.warung.monitor.feature.home.domain.DetectionRect
import id.warung.monitor.feature.home.domain.EngineAnalysis
import id.warung.monitor.feature.home.domain.EngineAnalysisSource
import id.warung.monitor.feature.home.domain.EnginePhase
import id.warung.monitor.feature.home.domain.EngineStatus
import id.warung.monitor.feature.home.domain.EngineStatusSource
import id.warung.monitor.feature.home.domain.StreamErrorKind
import javax.inject.Inject
import javax.inject.Singleton
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/**
 * Reads the Rust health snapshot without ever starting the engine implicitly.
 *
 * A missing `libcore_ffi.so` or a failed `health()` degrades to
 * [EngineStatus.Unavailable]; Home then keeps showing an em dash instead of
 * inventing zeroes. The engine only reports the camera that was actually
 * started, so a stale session can never be attributed to another profile.
 *
 * One Home poll reads the engine twice - once for [read] and once for
 * [readAnalysis] - and Rust holds the same state lock while it fingerprints a
 * frame, so a second read is a second chance to wait behind inference. The two
 * UI reads therefore share one snapshot for [SNAPSHOT_TTL_MS]; a test pins that
 * three consumers inside one second cost at most two FFI calls.
 */
@Singleton
class RustEngineStatusSource(
    private val engine: () -> Engine?,
    private val nowMillis: () -> Long = { System.nanoTime() / 1_000_000L },
) : EngineStatusSource, EngineAnalysisSource {

    @Inject
    constructor(engineProvider: EngineProvider) : this(engineProvider::engineOrNull)

    private val snapshotLock = Mutex()
    private var snapshotEngine: Engine? = null
    private var snapshotHealth: EngineHealth? = null
    private var snapshotAtMs: Long = 0L
    /**
     * Scope that belonged to the same snapshot as [snapshotHealth].
     *
     * Cached with the health read rather than polled on its own: the blue
     * outline only changes when the user re-maps a table, and the overlay
     * already asks for boxes four times a second. `null` here means "not read
     * yet", which is not the same as "no scope" - Rust reports no scope with a
     * `null` region, and both must draw nothing (`Q-13`).
     */
    private var snapshotRegion: AnalysisScope? = null

    /**
     * Health snapshot shared by [read] and [readAnalysis].
     *
     * A cache hit skips the FFI call entirely. The entry is scoped to the engine
     * instance: a new session (after `stop`/`start`) reads fresh instead of
     * reusing the previous camera's numbers.
     */
    private suspend fun snapshot(engine: Engine): EngineHealth {
        snapshotLock.withLock {
            val stamp = nowMillis()
            val cached = snapshotHealth
            if (cached != null && snapshotEngine === engine && stamp - snapshotAtMs in 0 until SNAPSHOT_TTL_MS) {
                return cached
            }
            val fresh = engine.health()
            snapshotEngine = engine
            snapshotHealth = fresh
            // Read under the same cache entry: a failed scope read must never
            // fail the health read, and a scope is only meaningful together
            // with the session that produced it.
            snapshotRegion = try {
                engine.analysisRegion()?.toScope()
            } catch (_: Throwable) {
                null
            }
            snapshotAtMs = stamp
            return fresh
        }
    }

    override suspend fun read(camera: CameraProfile?): EngineStatus = withContext(Dispatchers.IO) {
        val engine = engine() ?: return@withContext unavailable(camera)
        try {
            val health = snapshot(engine)
            val phase = when (health.stream) {
                id.warung.monitor.core.StreamStatus.CONNECTED -> EnginePhase.Live
                id.warung.monitor.core.StreamStatus.CONNECTING -> EnginePhase.Connecting
                id.warung.monitor.core.StreamStatus.IDLE -> EnginePhase.Idle
                id.warung.monitor.core.StreamStatus.UNREACHABLE,
                id.warung.monitor.core.StreamStatus.TIMEOUT,
                id.warung.monitor.core.StreamStatus.AUTH_FAILED,
                id.warung.monitor.core.StreamStatus.PROTOCOL,
                id.warung.monitor.core.StreamStatus.CLOSED,
                id.warung.monitor.core.StreamStatus.ERROR,
                -> EnginePhase.Failed
            }
            EngineStatus(
                available = true,
                cameraId = health.cameraId.ifBlank { null },
                phase = phase,
                failure = health.stream.toErrorKind(),
                // Rust raises `needsRecalibration` both when the live aspect
                // ratio changed and when the camera itself moved; OR-ing the
                // explicit `viewMoved` flag keeps the notice honest even if
                // those two signals are ever split again.
                needsRecalibration = health.needsRecalibration || health.viewMoved,
                viewChangedFraction = health.viewChangedFraction
                    .takeIf { it > 0f || health.viewMoved },
                framesIn = health.framesIn.toLong(),
                tables = health.tables.toInt(),
                availableCount = health.tablesAvailable.toInt(),
                occupiedCount = health.tablesOccupied.toInt(),
                unknownCount = health.tablesUnknown.toInt(),
                modelReady = health.modelReady,
                demo = camera?.source is CameraSource.Demo,
                rssKb = health.rssKb.takeIf { it > 0uL }?.toLong(),
                framesDropped = health.framesDropped.toLong(),
                inferenceP50Ms = health.inferenceP50Ms.takeIf { health.framesSampled > 0uL }?.toLong(),
                inferenceP95Ms = health.inferenceP95Ms.takeIf { health.framesSampled > 0uL }?.toLong(),
            )
        } catch (error: CancellationException) {
            throw error
        } catch (_: Throwable) {
            unavailable(camera)
        }
    }

    /**
     * Per-table status and person boxes from the same engine snapshot.
     *
     * A failed or absent read returns `null`, which the ViewModel treats as
     * "hide the panel" rather than "zero tables". Person boxes are rounded to
     * normalised floats here so Compose never re-derives geometry from pixels.
     */
    override suspend fun readAnalysis(camera: CameraProfile?): EngineAnalysis? =
        withContext(Dispatchers.IO) {
            val engine = engine() ?: return@withContext null
            try {
                val health = snapshot(engine)
                val tables = engine.tables()
                val boxes = engine.lastDetections()
                EngineAnalysis(
                    tables = tables.map { table ->
                        AnalysisTable(
                            id = table.tableId,
                            label = table.label.ifBlank { table.tableId },
                            status = when (table.status) {
                                id.warung.monitor.core.TableStatus.AVAILABLE -> AnalysisStatus.Available
                                id.warung.monitor.core.TableStatus.OCCUPIED -> AnalysisStatus.Occupied
                                id.warung.monitor.core.TableStatus.UNKNOWN -> AnalysisStatus.Unknown
                            },
                            persons = table.personsInRegion.toInt(),
                            confidence = table.confidence,
                            sinceMillis = table.sinceMs.toLong(),
                        )
                    },
                    detections = boxes.toDetectionRects(),
                    inferenceFps = health.inferenceFps,
                    lastAnalysisAgeMillis = health.lastInferenceAgeMs
                        .takeIf { health.framesSampled > 0uL }
                        ?.toLong(),
                    frameToInferenceMillis = health.frameToInferenceMs
                        .takeIf { health.framesSampled > 0uL }
                        ?.toLong(),
                    frameSeq = health.framesSampled.toLong(),
                    scopeRegion = snapshotRegion,
                )
            } catch (error: CancellationException) {
                throw error
            } catch (_: Throwable) {
                null
            }
        }

    /**
     * Person boxes only, for the fast overlay cadence.
     *
     * Skips the table mapping the full read performs: the overlay repaints four
     * times a second and only needs geometry (`docs/detection-quality-todo.md`
     * Q-02). `ageMs` comes from Rust, so Kotlin never has to guess how old a
     * box is from when it happened to poll.
     */
    override suspend fun readDetections(camera: CameraProfile?): List<DetectionRect>? =
        withContext(Dispatchers.IO) {
            val engine = engine() ?: return@withContext null
            try {
                engine.lastDetections().toDetectionRects()
            } catch (error: CancellationException) {
                throw error
            } catch (_: Throwable) {
                null
            }
        }

    /**
     * Converts FFI boxes, carrying Rust's measured age through unchanged.
     *
     * The overlay uses it to hide a payload that no longer matches the picture;
     * re-stamping it here would defeat the purpose.
     */
    private fun List<id.warung.monitor.core.DetectionBox>.toDetectionRects(): List<DetectionRect> =
        map { box ->
            DetectionRect(
                left = box.x,
                top = box.y,
                width = box.width,
                height = box.height,
                confidence = box.confidence,
                ageMillis = box.ageMs.toLong(),
                stale = box.stale,
                inRegion = box.inRegion,
            )
        }

    /**
     * Rectangle Rust derived from the mapped polygons, or `null` when it has
     * none to report.
     *
     * A rectangle with no area is dropped instead of drawn as a hairline: an
     * empty mapping is "nothing is watched", not a degenerate outline.
     */
    private fun id.warung.monitor.core.AnalysisRegion.toScope(): AnalysisScope? {
        val scope = AnalysisScope(x = x, y = y, width = width, height = height)
        return scope.takeIf { it.isDrawable }
    }

    private fun unavailable(camera: CameraProfile?): EngineStatus =
        EngineStatus.Unavailable.copy(demo = camera?.source is CameraSource.Demo)

    /**
     * Exhaustive on purpose: a new Rust status must fail compilation here
     * instead of silently degrading to "Stream gagal".
     */
    private fun id.warung.monitor.core.StreamStatus.toErrorKind(): StreamErrorKind? = when (this) {
        id.warung.monitor.core.StreamStatus.UNREACHABLE -> StreamErrorKind.Unreachable
        id.warung.monitor.core.StreamStatus.TIMEOUT -> StreamErrorKind.Timeout
        id.warung.monitor.core.StreamStatus.AUTH_FAILED -> StreamErrorKind.AuthFailed
        id.warung.monitor.core.StreamStatus.PROTOCOL -> StreamErrorKind.Protocol
        id.warung.monitor.core.StreamStatus.CLOSED -> StreamErrorKind.Closed
        id.warung.monitor.core.StreamStatus.ERROR -> StreamErrorKind.Unknown
        // Live or not yet started: nothing failed, so there is no cause to show.
        id.warung.monitor.core.StreamStatus.CONNECTED,
        id.warung.monitor.core.StreamStatus.CONNECTING,
        id.warung.monitor.core.StreamStatus.IDLE,
        -> null
    }

    internal companion object {
        /**
         * How long one snapshot serves both UI reads.
         *
         * Home polls at 1 s (`HomeViewModel.pollInterval`); a shorter TTL would
         * let the two reads split again, a longer one would delay the visible
         * status. The pump keeps its own read path because it needs minimal
         * latency, not a 1 Hz view.
         */
        const val SNAPSHOT_TTL_MS: Long = 900L
    }
}
