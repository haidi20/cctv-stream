package id.warung.monitor.feature.home.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import id.warung.monitor.core.model.CameraId
import id.warung.monitor.core.model.CameraLabel
import id.warung.monitor.core.model.CameraProfile
import id.warung.monitor.core.model.CameraSource
import id.warung.monitor.core.model.TableSummary
import id.warung.monitor.feature.home.domain.FrameDeliveryHealth
import id.warung.monitor.feature.home.domain.HomeUiState
import id.warung.monitor.feature.home.domain.StreamUiState
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * The frozen-total banner is only useful if it names the cause and offers a
 * way out, and only while the video is actually playing
 * (docs/kotlin-rust-gaps.md G-05).
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [33], qualifiers = "w411dp-h891dp-xxhdpi")
class HomeFrameDeliveryNoticeTest {

    @get:Rule
    val composeRule = createComposeRule()

    private val camera = CameraProfile(
        id = CameraId("cam-1"),
        label = CameraLabel("Kamera Warung"),
        source = CameraSource.Demo,
        createdAt = 1L,
        updatedAt = 1L,
    )

    private fun render(state: HomeUiState, onRetry: () -> Unit = {}) {
        composeRule.setContent {
            Box(modifier = Modifier.fillMaxSize()) {
                HomeScreen(
                    state = state,
                    onScan = {},
                    onOpenCamera = {},
                    onDismissScan = {},
                    onManageCameras = {},
                    onOpenSettings = {},
                    onLogout = {},
                    onRetry = onRetry,
                    preview = { _, _ -> },
                )
            }
        }
    }

    private fun liveState(health: FrameDeliveryHealth) = HomeUiState(
        cameras = listOf(camera),
        camera = camera,
        summary = TableSummary(available = 3, occupied = 2, unknown = 0),
        stream = StreamUiState.Live(1_000L),
        frameDelivery = health,
        loading = false,
    )

    @Test
    fun a_healthy_pump_shows_no_banner() {
        render(liveState(FrameDeliveryHealth.Healthy))

        composeRule.onNodeWithTag("frame-delivery-notice").assertDoesNotExist()
    }

    @Test
    fun a_failing_pump_names_the_cause_and_offers_a_reload() {
        render(
            liveState(
                FrameDeliveryHealth(
                    failing = true,
                    consecutiveFailures = 3,
                    lastFailureKind = "IllegalArgumentException",
                ),
            ),
        )

        composeRule.onNodeWithTag("frame-delivery-notice").assertIsDisplayed()
        composeRule
            .onNodeWithText("Deteksi berhenti: frame video tidak sampai ke engine.")
            .assertIsDisplayed()
        composeRule
            .onNodeWithText(
                "Angka di atas tidak bergerak sampai video dibuka ulang " +
                    "(kegagalan: IllegalArgumentException, 3x).",
            )
            .assertIsDisplayed()
    }

    @Test
    fun the_reload_button_calls_the_retry_callback() {
        var retries = 0
        render(
            liveState(FrameDeliveryHealth(failing = true, consecutiveFailures = 4)),
            onRetry = { retries += 1 },
        )

        composeRule.onNodeWithTag("frame-delivery-retry").performClick()

        assertEquals(1, retries)
    }

    @Test
    fun a_dead_stream_never_shows_a_stale_pump_warning() {
        render(
            HomeUiState(
                cameras = listOf(camera),
                camera = camera,
                stream = StreamUiState.Failed(
                    id.warung.monitor.feature.home.domain.StreamErrorKind.Timeout,
                ),
                frameDelivery = FrameDeliveryHealth(failing = true, consecutiveFailures = 9),
                loading = false,
            ),
        )

        composeRule.onNodeWithTag("frame-delivery-notice").assertDoesNotExist()
    }
}
