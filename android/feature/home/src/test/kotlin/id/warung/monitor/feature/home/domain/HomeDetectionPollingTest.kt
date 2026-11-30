package id.warung.monitor.feature.home.domain

import id.warung.monitor.core.model.CameraId
import id.warung.monitor.core.model.CameraSource
import id.warung.monitor.feature.cameras.data.InMemoryCameraRepository
import id.warung.monitor.feature.cameras.session.InMemoryCameraSession
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.cancel
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

/**
 * The box loop must keep a live stream fresh on a cool phone and back off when
 * the device reports heat or low RAM (`docs/detection-quality-todo.md` Q-02).
 * Both cadences are checked on virtual time so the test is instant and exact.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class HomeDetectionPollingTest {

    private val dispatcher = UnconfinedTestDispatcher()

    @Before
    fun setUp() {
        Dispatchers.setMain(dispatcher)
    }

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private fun viewModel(
        analysis: MutableAnalysisSource,
        throttle: DetectionPollThrottle,
    ) = HomeViewModel(
        repository = InMemoryCameraRepository(
            listOf(profile(source = CameraSource.Rtsp("192.168.1.64", 554, "/stream"))),
        ),
        session = InMemoryCameraSession(),
        statusSource = MutableStatusSource(status()),
        preview = RecordingPreview(),
        clock = { 1_000L },
        pollInterval = HomePollInterval(1_000L, detectionsMillis = 250L),
        analysisSource = analysis,
        detectionThrottle = throttle,
    )

    /** Drives the model to the state the loop actually reads from. */
    private suspend fun live(
        model: HomeViewModel,
        scheduler: kotlinx.coroutines.test.TestCoroutineScheduler,
    ) {
        scheduler.runCurrent()
        model.selectCamera(CameraId("cam-1"))
        model.refreshStatus()
        scheduler.runCurrent()
    }

    /**
     * The box loop is intentionally endless, so it must be cancelled before
     * `runTest` drains the scheduler or the virtual clock never goes idle.
     */
    private inline fun <T> withModel(model: HomeViewModel, block: () -> T): T = try {
        block()
    } finally {
        model.viewModelScope.cancel()
    }

    @Test
    fun a_cool_phone_refreshes_the_boxes_four_times_a_second() = runTest(dispatcher) {
        val analysis = MutableAnalysisSource(analysis())
        val model = viewModel(analysis, DetectionPollThrottle.Never)
        withModel(model) {
            live(model, testScheduler)

            testScheduler.advanceTimeBy(1_100L)
            testScheduler.runCurrent()

            assertEquals(
                "1 100 ms at a 250 ms cadence must produce four box reads",
                4,
                analysis.detectionReads,
            )
        }
    }

    @Test
    fun a_hot_phone_slows_the_boxes_to_400_ms() = runTest(dispatcher) {
        val analysis = MutableAnalysisSource(analysis())
        val model = viewModel(analysis, DetectionPollThrottle { true })
        withModel(model) {
            live(model, testScheduler)

            testScheduler.advanceTimeBy(1_100L)
            testScheduler.runCurrent()

            assertEquals(
                "1 100 ms at a throttled 400 ms cadence must produce two box reads",
                2,
                analysis.detectionReads,
            )
        }
    }

    @Test
    fun the_verdict_is_read_every_tick_so_heat_can_arrive_mid_stream() = runTest(dispatcher) {
        val analysis = MutableAnalysisSource(analysis())
        var hot = false
        val model = viewModel(analysis, DetectionPollThrottle { hot })
        withModel(model) {
            live(model, testScheduler)

            testScheduler.advanceTimeBy(300L)
            testScheduler.runCurrent()
            assertEquals("one cool tick at 250 ms", 1, analysis.detectionReads)

            hot = true
            testScheduler.advanceTimeBy(700L)
            testScheduler.runCurrent()

            assertEquals(
                "reads at 250 ms, 500 ms, and then 900 ms once heat is seen",
                3,
                analysis.detectionReads,
            )

            testScheduler.advanceTimeBy(300L)
            testScheduler.runCurrent()

            assertEquals(
                "the next hot tick lands 400 ms after 900 ms, not 250 ms later",
                4,
                analysis.detectionReads,
            )
        }
    }

    @Test
    fun a_throwing_verdict_keeps_the_overlay_running() = runTest(dispatcher) {
        val analysis = MutableAnalysisSource(analysis())
        val model = viewModel(
            analysis,
            DetectionPollThrottle { throw IllegalStateException("binder died") },
        )
        withModel(model) {
            live(model, testScheduler)

            testScheduler.advanceTimeBy(1_100L)
            testScheduler.runCurrent()

            assertTrue(
                "a failed platform read must not stall the boxes",
                analysis.detectionReads >= 3,
            )
        }
    }
}
