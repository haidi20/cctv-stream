package id.warung.monitor.feature.home.domain

import id.warung.monitor.core.model.CameraId
import id.warung.monitor.feature.cameras.data.InMemoryCameraRepository
import id.warung.monitor.feature.cameras.session.InMemoryCameraSession
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

/** A pump verdict the test can change, without a TextureView or a real pump. */
private class MutableFrameDeliverySource(
    initial: FrameDeliveryHealth = FrameDeliveryHealth.Healthy,
) : FrameDeliveryHealthSource {
    private val state = MutableStateFlow(initial)
    val emits: Int get() = count
    private var count = 0

    override fun health(): kotlinx.coroutines.flow.Flow<FrameDeliveryHealth> =
        kotlinx.coroutines.flow.flow {
            state.collect {
                count += 1
                emit(it)
            }
        }

    fun emit(health: FrameDeliveryHealth) {
        state.value = health
    }
}

/** Home must never leave a frozen total without a visible cause (G-05). */
@OptIn(ExperimentalCoroutinesApi::class)
class HomeFrameDeliveryTest {

    private val dispatcher = UnconfinedTestDispatcher()

    @Before
    fun setUp() {
        Dispatchers.setMain(dispatcher)
    }

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    private fun viewModel(source: FrameDeliveryHealthSource) = HomeViewModel(
        repository = InMemoryCameraRepository(listOf(profile())),
        session = InMemoryCameraSession(),
        statusSource = MutableStatusSource(),
        preview = RecordingPreview(),
        clock = { 1_000L },
        pollInterval = HomePollInterval(0L),
        frameDelivery = source,
    )

    @Test
    fun a_failing_pump_reaches_the_screen_state() = runTest(dispatcher) {
        val source = MutableFrameDeliverySource()
        val model = viewModel(source)
        testScheduler.runCurrent()
        assertFalse(model.state.value.frameDelivery.failing)

        source.emit(
            FrameDeliveryHealth(
                failing = true,
                consecutiveFailures = 3,
                lastFailureKind = "IllegalArgumentException",
            ),
        )
        testScheduler.runCurrent()

        assertTrue(model.state.value.frameDelivery.failing)
        assertEquals(3, model.state.value.frameDelivery.consecutiveFailures)
    }

    @Test
    fun a_recovered_pump_clears_the_verdict() = runTest(dispatcher) {
        val source = MutableFrameDeliverySource(
            FrameDeliveryHealth(failing = true, consecutiveFailures = 5, lastFailureKind = "X"),
        )
        val model = viewModel(source)
        testScheduler.runCurrent()
        assertTrue(model.state.value.frameDelivery.failing)

        source.emit(FrameDeliveryHealth.Healthy)
        testScheduler.runCurrent()

        assertFalse(model.state.value.frameDelivery.failing)
        assertEquals(0, model.state.value.frameDelivery.consecutiveFailures)
    }

    @Test
    fun a_source_that_throws_does_not_take_home_down() = runTest(dispatcher) {
        val model = HomeViewModel(
            repository = InMemoryCameraRepository(listOf(profile())),
            session = InMemoryCameraSession(),
            statusSource = MutableStatusSource(),
            preview = RecordingPreview(),
            clock = { 1_000L },
            pollInterval = HomePollInterval(0L),
            frameDelivery = FrameDeliveryHealthSource {
                kotlinx.coroutines.flow.flow { throw IllegalStateException("boom") }
            },
        )
        testScheduler.runCurrent()

        assertFalse(
            "a failed source must not be shown as a pump failure",
            model.state.value.frameDelivery.failing,
        )
        assertEquals(1, model.state.value.cameras.size)
    }
}
