package id.warung.monitor.feature.home.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.Crossfade
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.foundation.Canvas
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.roundToInt
import id.warung.monitor.core.model.CameraId
import id.warung.monitor.core.model.CameraProfile
import id.warung.monitor.core.model.CameraSource
import id.warung.monitor.core.model.NormalizedPoint
import id.warung.monitor.core.model.TableSummary
import id.warung.monitor.core.ui.format.TimeFormat
import id.warung.monitor.feature.cameras.session.CountingReason
import id.warung.monitor.feature.cameras.session.CountingState
import id.warung.monitor.feature.cameras.ui.ScanRow
import id.warung.monitor.feature.cameras.ui.ScanUiState
import id.warung.monitor.feature.home.domain.AnalysisScope
import id.warung.monitor.feature.home.domain.AnalysisStatus
import id.warung.monitor.feature.home.domain.AnalysisTable
import id.warung.monitor.feature.home.domain.CountingNotice
import id.warung.monitor.feature.home.domain.DetectionOverlayStyle
import id.warung.monitor.feature.home.domain.DetectionRect
import id.warung.monitor.feature.home.domain.FrameDeliveryHealth
import id.warung.monitor.feature.home.domain.HomeOverlay
import id.warung.monitor.feature.home.domain.HomePowerMode
import id.warung.monitor.feature.home.domain.HomeUiState
import id.warung.monitor.feature.home.domain.NetworkReach
import id.warung.monitor.feature.home.domain.StreamErrorKind
import id.warung.monitor.feature.home.domain.StreamUiState
import id.warung.monitor.feature.home.domain.VideoAspect

/**
 * Stateless Home. Width, never orientation, selects one column or two panels.
 *
 * [preview] is a slot: the app injects Media3, a demo canvas, or nothing, while
 * this module owns layout, the two totals, and every empty/error rule. The slot
 * hands back the decoded frame size, because the card must match the frame
 * before any normalised detection box is drawn.
 */
@Composable
fun HomeScreen(
    state: HomeUiState,
    onScan: () -> Unit,
    scanState: ScanUiState = ScanUiState.Idle,
    onRetryScan: () -> Unit = {},
    onOpenCamera: (CameraId) -> Unit,
    onDismissScan: () -> Unit,
    onManageCameras: () -> Unit,
    onOpenSettings: () -> Unit,
    onLogout: () -> Unit,
    onRetry: () -> Unit,
    preview: @Composable (CameraProfile, (Int, Int) -> Unit) -> Unit,
    modifier: Modifier = Modifier,
    powerMode: HomePowerMode = HomePowerMode.Standard,
    appVersion: String = "",
    devMode: Boolean = false,
    onMonitoringChange: (Boolean) -> Unit = {},
    onReconnect: () -> Unit = {},
    onAnalysisChange: (Boolean) -> Unit = {},
    onOpenDevCamera: (() -> Unit)? = null,
) {
    BoxWithConstraints(
        modifier = modifier
            .fillMaxSize()
            .background(MaterialTheme.colorScheme.background)
            .safeDrawingPadding(),
    ) {
        if (maxWidth >= 600.dp) {
            WideHome(state, onScan, onManageCameras, onOpenSettings, onLogout, onRetry, preview, powerMode, appVersion, devMode, onMonitoringChange, onReconnect, onAnalysisChange, onOpenDevCamera)
        } else {
            CompactHome(state, onScan, onManageCameras, onOpenSettings, onLogout, onRetry, preview, powerMode, appVersion, devMode, onMonitoringChange, onReconnect, onAnalysisChange, onOpenDevCamera)
        }
        BackOnlineToast(
            visible = state.justReconnected,
            modifier = Modifier.align(Alignment.TopCenter),
        )
    }

    if (state.overlay is HomeOverlay.Scan) {
        ScanSheet(
            state = state,
            scanState = scanState,
            onOpenCamera = onOpenCamera,
            onRetryScan = onRetryScan,
            onManageCameras = onManageCameras,
            onDismiss = onDismissScan,
        )
    }
}

@Composable
private fun FrameDeliveryNotice(state: HomeUiState, onRetry: () -> Unit) {
    val health = state.frameDelivery
    if (!health.failing) return
    if (state.stream !is StreamUiState.Live) return
    Card(modifier = Modifier.fillMaxWidth().padding(top = 8.dp).testTag("frame-delivery-notice")) {
        Column(modifier = Modifier.fillMaxWidth().padding(12.dp)) {
            Text(
                text = "Deteksi berhenti: frame video tidak sampai ke engine.",
                style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.testTag("frame-delivery-reason"),
            )
            Text(
                text = frameDeliveryDetail(health),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(8.dp))
            Button(
                onClick = onRetry,
                modifier = Modifier.fillMaxWidth().testTag("frame-delivery-retry"),
            ) { Text("Muat ulang video") }
        }
    }
}

/**
 * Second line under the frozen-total warning.
 *
 * Names the failing class and the streak length when the pump knows them,
 * because a class name tells support what "nothing detected" does not.
 */
internal fun frameDeliveryDetail(health: FrameDeliveryHealth): String {
    val kind = health.lastFailureKind ?: return "Angka di atas tidak bergerak sampai video dibuka ulang."
    return "Angka di atas tidak bergerak sampai video dibuka ulang (kegagalan: " +
        "$kind, ${health.consecutiveFailures}x)."
}

@Composable
private fun CompactHome(
    state: HomeUiState,
    onScan: () -> Unit,
    onManageCameras: () -> Unit,
    onOpenSettings: () -> Unit,
    onLogout: () -> Unit,
    onRetry: () -> Unit,
    preview: @Composable (CameraProfile, (Int, Int) -> Unit) -> Unit,
    powerMode: HomePowerMode,
    appVersion: String,
    devMode: Boolean,
    onMonitoringChange: (Boolean) -> Unit,
    onReconnect: () -> Unit,
    onAnalysisChange: (Boolean) -> Unit,
    onOpenDevCamera: (() -> Unit)?,
) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .testTag("home-compact")
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 12.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth().statusBarsPadding(),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            VersionBadge(appVersion)
            Spacer(Modifier.weight(1f))
            if (devMode) {
                // Debug builds advertise themselves at the top-right, before
                // the overflow menu, per docs/add-feature.md "mode dev".
                DevelBadge(modifier = Modifier.padding(end = 8.dp))
            }
            OverlayMenu(onManageCameras, onOpenSettings, onLogout)
        }
        MonitoringMasterRow(state, onMonitoringChange)
        if (devMode && onOpenDevCamera != null) {
            DevCameraShortcut(onOpenDevCamera)
            Spacer(Modifier.height(8.dp))
        }
        // Video first, analysis directly under it: the frame the numbers
        // describe must be the thing the user is looking at.
        VideoCard(state, preview)
        Spacer(Modifier.height(8.dp))
        AnalysisToggleRow(state, onAnalysisChange)
        ConnectivityBanner(state)
        AnalysisSection(state, onManageCameras)
        StatusText(state)
        RecalibrationNotice(state, onManageCameras)
        SaverNotice(powerMode)
        Spacer(Modifier.height(12.dp))
        Totals(state)
        CountingNoticeLine(state, onManageCameras)
        FrameDeliveryNotice(state, onRetry)
        Spacer(Modifier.height(16.dp))
        PrimaryActions(state, onScan, onRetry, onReconnect)
        Spacer(Modifier.height(24.dp))
    }
}

@Composable
private fun WideHome(
    state: HomeUiState,
    onScan: () -> Unit,
    onManageCameras: () -> Unit,
    onOpenSettings: () -> Unit,
    onLogout: () -> Unit,
    onRetry: () -> Unit,
    preview: @Composable (CameraProfile, (Int, Int) -> Unit) -> Unit,
    powerMode: HomePowerMode,
    appVersion: String,
    devMode: Boolean,
    onMonitoringChange: (Boolean) -> Unit,
    onReconnect: () -> Unit,
    onAnalysisChange: (Boolean) -> Unit,
    onOpenDevCamera: (() -> Unit)?,
) {
    Row(
        modifier = Modifier.fillMaxSize().testTag("home-wide").padding(12.dp),
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Box(
            modifier = Modifier.weight(1.6f).fillMaxHeight(),
            contentAlignment = Alignment.Center,
        ) {
            VideoCard(state, preview)
        }
        Column(
            modifier = Modifier
                .weight(1f)
                .widthIn(max = 420.dp)
                .fillMaxHeight()
                .navigationBarsPadding(),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                VersionBadge(appVersion)
                Spacer(Modifier.weight(1f))
                if (devMode) {
                    DevelBadge(modifier = Modifier.padding(end = 8.dp))
                }
                OverlayMenu(onManageCameras, onOpenSettings, onLogout)
            }
            MonitoringMasterRow(state, onMonitoringChange)
            if (devMode && onOpenDevCamera != null) {
                DevCameraShortcut(onOpenDevCamera)
                Spacer(Modifier.height(8.dp))
            }
            Column(modifier = Modifier.weight(1f).verticalScroll(rememberScrollState())) {
                CameraTitle(state)
                ConnectivityBanner(state)
                AnalysisToggleRow(state, onAnalysisChange)
                AnalysisSection(state, onManageCameras)
                StatusText(state)
                RecalibrationNotice(state, onManageCameras)
                SaverNotice(powerMode)
                Spacer(Modifier.height(16.dp))
                Totals(state, stacked = true)
                CountingNoticeLine(state, onManageCameras)
                FrameDeliveryNotice(state, onRetry)
            }
            Spacer(Modifier.height(12.dp))
            PrimaryActions(state, onScan, onRetry, onReconnect)
        }
    }
}

/** Small `v0.1.0` chip; hidden when the caller has no version. */
/**
 * Master switch. Off hides the saved camera lists and stops the open stream;
 * the cameras stay saved so turning it back on restores them unchanged.
 */
@Composable
private fun MonitoringMasterRow(
    state: HomeUiState,
    onMonitoringChange: (Boolean) -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .testTag("monitoring-master")
            .padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = if (state.monitoringEnabled) "Monitoring aktif" else "Monitoring nonaktif",
                style = MaterialTheme.typography.labelLarge,
            )
            Text(
                text = if (state.monitoringEnabled) {
                    "${state.monitoringCameras.size} kamera ikut dipantau"
                } else {
                    "Daftar kamera disembunyikan sampai diaktifkan lagi"
                },
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Switch(
            checked = state.monitoringEnabled,
            onCheckedChange = onMonitoringChange,
            modifier = Modifier.testTag("monitoring-master-switch"),
        )
    }
}

@Composable
private fun AnalysisToggleRow(
    state: HomeUiState,
    onAnalysisChange: (Boolean) -> Unit,
) {
    val needsMapping = state.needsMapping
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .testTag("analysis-toggle-row")
            .padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = when {
                    needsMapping -> "Analisa menunggu peta meja"
                    state.analysisEnabled -> "Analisa berjalan"
                    else -> "Analisa dijeda"
                },
                style = MaterialTheme.typography.labelLarge,
            )
            Text(
                text = when {
                    needsMapping ->
                        "Gambar poligon meja dulu supaya sistem bisa menilai kursi kosong/terisi"
                    state.analysisEnabled -> "Sistem membaca frame kamera terbaru"
                    else ->
                        "Tekan mulai untuk membaca frame terbaru dari stream yang sedang berjalan"
                },
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Switch(
            checked = state.analysisEnabled,
            onCheckedChange = onAnalysisChange,
            enabled = state.monitoringEnabled && state.camera != null && !needsMapping,
            modifier = Modifier.testTag("analysis-toggle"),
        )
    }
}

@Composable
private fun VersionBadge(version: String, modifier: Modifier = Modifier) {
    if (version.isBlank()) return
    Text(
        text = "v$version",
        style = MaterialTheme.typography.labelSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = modifier.testTag("app-version"),
    )
}

/** Debug-only marker; release builds never call this. */
@Composable
private fun DevelBadge(modifier: Modifier = Modifier) {
    Text(
        text = "devel",
        style = MaterialTheme.typography.labelSmall,
        color = Color.White,
        modifier = modifier
            .background(MaterialTheme.colorScheme.error, RoundedCornerShape(4.dp))
            .padding(horizontal = 6.dp, vertical = 2.dp)
            .testTag("devel-badge"),
    )
}

/** Debug-only one-tap shortcut to the seeded test camera. */
@Composable
private fun DevCameraShortcut(onOpen: () -> Unit) {
    Card(
        onClick = onOpen,
        modifier = Modifier.fillMaxWidth().testTag("dev-camera-shortcut"),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.primaryContainer),
    ) {
        Column(modifier = Modifier.fillMaxWidth().padding(12.dp)) {
            Text("CCTV 1", style = MaterialTheme.typography.titleSmall)
            Text(
                text = "Ketuk untuk membuka video uji coba.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

/**
 * Analysis block under the video.
 *
 * A camera with no saved polygons gets an actionable prompt instead of an
 * empty panel: Rust cannot answer "kosong/terisi" before a polygon exists, and
 * showing zero rows would read like "no tables".
 */
@Composable
private fun AnalysisSection(state: HomeUiState, onManageCameras: () -> Unit) {
    when {
        state.needsMapping -> MappingPrompt(state, onManageCameras)
        else -> AnalysisPanel(state)
    }
}

@Composable
private fun MappingPrompt(state: HomeUiState, onManageCameras: () -> Unit) {
    Card(
        modifier = Modifier.fillMaxWidth().testTag("mapping-prompt"),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
    ) {
        Column(modifier = Modifier.fillMaxWidth().padding(12.dp)) {
            Text("Peta meja belum ada", style = MaterialTheme.typography.titleSmall)
            Text(
                text = if (state.camera == null) {
                    "Pilih kamera dulu, lalu gambar poligon meja di atas videonya."
                } else {
                    "Gambar poligon tiap meja di atas video kamera. Analisa kosong/terisi " +
                        "baru muncul setelah peta tersimpan."
                },
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(8.dp))
            Button(
                onClick = onManageCameras,
                modifier = Modifier.fillMaxWidth().testTag("mapping-action"),
            ) {
                Text("Gambar peta meja")
            }
        }
    }
}

/**
 * One fixed line explaining why the totals are an em dash.
 *
 * The engine distinguishes a missing model, a missing runtime, low RAM, an
 * empty map, and a failed start; discarding that decision is what made the
 * screen look broken (`docs/kotlin-rust-gaps.md` G-02). Hidden while
 * [HomeUiState.counting] is `Unknown`/`Active`, and hidden when the map prompt
 * already says the same thing, so the user never reads it twice.
 */
@Composable
private fun CountingNoticeLine(state: HomeUiState, onManageCameras: () -> Unit) {
    val inactive = state.counting as? CountingState.Inactive ?: return
    if (state.needsMapping) return
    val reason: CountingReason = inactive.reason
    Card(
        modifier = Modifier.fillMaxWidth().padding(top = 8.dp).testTag("counting-notice"),
        colors = CardDefaults.cardColors(
            containerColor = MaterialTheme.colorScheme.surfaceVariant,
        ),
    ) {
        Column(modifier = Modifier.fillMaxWidth().padding(12.dp)) {
            Text(
                text = CountingNotice.message(reason),
                style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.testTag("counting-reason"),
            )
            Text(
                text = CountingNotice.hint(reason),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (CountingNotice.needsMapping(reason)) {
                Spacer(Modifier.height(8.dp))
                Button(
                    onClick = onManageCameras,
                    modifier = Modifier.fillMaxWidth().testTag("counting-map-action"),
                ) {
                    Text("Petakan meja")
                }
            }
        }
    }
}

/**
 * Per-table rows plus the box count, all owned by Rust.
 *
 * Rendered only when Rust has a configuration for the active camera; a
 * stopped engine leaves the panel hidden instead of showing zero tables.
 */
@Composable
private fun AnalysisPanel(state: HomeUiState) {
    val tables = state.tables ?: return
    Card(
        modifier = Modifier.fillMaxWidth().testTag("analysis-panel"),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
    ) {
        Column(modifier = Modifier.fillMaxWidth().padding(12.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("Hasil analisa", style = MaterialTheme.typography.titleSmall)
                Spacer(Modifier.weight(1f))
                Text(
                    text = analysisCadence(state),
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.testTag("analysis-cadence"),
                )
            }
            val analysed = state.lastAnalysisMillis?.let(TimeFormat::clock)
            // Only people inside the mapped scope count as "terdeteksi": the
            // rest are drawn grey precisely because they are not customers, and
            // including them would make the number disagree with the green boxes
            // the user sees (`docs/detection-quality-todo.md` Q-13).
            val watched = state.detections.count { it.inRegion }
            Text(
                text = if (analysed == null) {
                    "Menunggu frame pertama"
                } else {
                    "Frame dianalisis $analysed · $watched orang di area pantau"
                },
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.testTag("analysis-time"),
            )
            val frameAt = state.analysisFrameAtMillis?.let(TimeFormat::dateTime)
            val delay = state.frameToInferenceMillis
            if (frameAt != null || delay != null || analysed == null) {
                Text(
                    text = when {
                        frameAt == null && delay == null ->
                            "Menunggu frame kamera · tanggal dan jam belum tersedia"
                        frameAt == null -> "delay stream ke analisa ${delay} ms"
                        delay == null -> "Frame dianalisis: $frameAt"
                        else -> "Frame dianalisis: $frameAt · delay stream ke analisa $delay ms"
                    },
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.testTag("analysis-frame-time"),
                )
            }
            Spacer(Modifier.height(8.dp))
            Text(
                text = "Total: ${tables.size} meja · ${tables.count { it.status == AnalysisStatus.Available }} kosong · " +
                    "${tables.count { it.status == AnalysisStatus.Occupied }} terisi · " +
                    "${tables.count { it.status == AnalysisStatus.Unknown }} tidak terpantau",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.testTag("analysis-totals"),
            )
        }
    }
}

private fun analysisCadence(state: HomeUiState): String {
    val fps = state.inferenceFps
    val age = state.lastAnalysisAgeMillis
    return when {
        fps <= 0.0 -> "belum aktif"
        age == null -> "target ${formatFps(fps)} FPS"
        age < 1_000L -> "target ${formatFps(fps)} FPS"
        else -> "target ${formatFps(fps)} FPS · ${age / 1_000L} dtk lalu"
    }
}

private fun formatFps(fps: Double): String =
    if (fps % 1.0 == 0.0) fps.toInt().toString() else String.format("%.1f", fps)

@Composable
private fun AnalysisRow(table: AnalysisTable) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(vertical = 3.dp).testTag("table-${table.id}"),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = table.label,
            style = MaterialTheme.typography.bodyMedium,
            modifier = Modifier.weight(1f),
        )
        Text(
            text = when (table.status) {
                AnalysisStatus.Available -> "kosong"
                AnalysisStatus.Occupied -> "${table.persons} orang"
                AnalysisStatus.Unknown -> "tidak terpantau"
            },
            style = MaterialTheme.typography.bodySmall,
            color = when (table.status) {
                AnalysisStatus.Available -> MaterialTheme.colorScheme.primary
                AnalysisStatus.Occupied -> MaterialTheme.colorScheme.error
                AnalysisStatus.Unknown -> MaterialTheme.colorScheme.onSurfaceVariant
            },
        )
    }
}

/**
 * Blue outlines of the saved table map - the analysis scope the user drew.
 *
 * This is the answer to "where is the computer vision actually looking?". The
 * footprints come from Room (a manual mapping) or, in dev, from the seeded
 * starter map; they are never derived from a detection. Drawn *under* the green
 * person boxes so a person inside a table is still readable, and clipped to the
 * video rect for the same reason the green stroke is (`Q-11`).
 *
 * The geometry is validated before it reaches this layer: [NormalizedPoint]
 * only holds finite `0..1` values, and [DetectionOverlayStyle.scopeFootprints]
 * drops degenerate or absurdly many polygons so a corrupt map cannot make the
 * overlay rebuild hundreds of paths on every detection frame. When the saved
 * footprints have not loaded yet, [fallback] - the rectangle Rust derived from
 * the same map - is outlined instead of leaving the overlay blank.
 */
@Composable
private fun ScopeOverlay(
    polygons: List<List<NormalizedPoint>>,
    modifier: Modifier = Modifier,
    fallback: AnalysisScope? = null,
) {
    val scopes = DetectionOverlayStyle.scopeFootprints(polygons, fallback)
    if (scopes.isEmpty()) return
    val strokeWidth = with(LocalDensity.current) {
        DetectionOverlayStyle.scopeStrokeWidthPx(density)
    }
    Canvas(modifier = modifier) {
        clipRect(0f, 0f, size.width, size.height) {
            val stroke = Stroke(width = strokeWidth)
            val outline = Color(DetectionOverlayStyle.ScopeColorArgb)
                .copy(alpha = DetectionOverlayStyle.ScopeAlpha)
            val fill = Color(DetectionOverlayStyle.ScopeColorArgb)
                .copy(alpha = DetectionOverlayStyle.ScopeFillAlpha)
            scopes.forEach { points ->
                // Projection lives in the domain object so the geometry is
                // JVM-testable; `null` means this footprint cannot be drawn.
                val projected = DetectionOverlayStyle.scopePathPoints(
                    points = points,
                    width = size.width,
                    height = size.height,
                ) ?: return@forEach
                val path = Path()
                projected.forEachIndexed { index, offset ->
                    if (index == 0) path.moveTo(offset.x, offset.y) else path.lineTo(offset.x, offset.y)
                }
                // Closed outline: a footprint is an area, and an unclosed path
                // would leave a gap that reads as a broken table edge.
                path.close()
                drawPath(path = path, color = fill)
                drawPath(path = path, color = outline, style = stroke)
            }
        }
    }
}

/**
 * Thin boxes over the preview. Coordinates are already normalised and clamped
 * by Rust; nothing here asks the engine for counts or geometry.
 *
 * Stroke width is density-scaled and opacity follows the detector confidence,
 * so a guess at 0.36 does not look like a solid hit at 0.92. Everything is
 * clipped to the video rect: a stroke straddles its path, so without the clip
 * half a line paints on the card border (`docs/detection-quality-todo.md` Q-11).
 */
@Composable
private fun DetectionOverlay(boxes: List<DetectionRect>, modifier: Modifier = Modifier) {
    // A payload older than the staleness budget is dropped whole: every box in
    // it came from the same frame, and a box that trails the person by a table
    // width is worse than no box at all (Q-02).
    val visibleBoxes = DetectionOverlayStyle.freshBoxes(boxes)
    if (visibleBoxes.isEmpty()) return
    val strokeWidth = with(LocalDensity.current) {
        DetectionOverlayStyle.strokeWidthPx(density)
    }
    Canvas(modifier = modifier) {
        clipRect(0f, 0f, size.width, size.height) {
            val stroke = Stroke(width = strokeWidth)
            visibleBoxes.forEach { box ->
                val visible = DetectionOverlayStyle.clippedToFrame(box) ?: return@forEach
                drawRect(
                    color = Color(DetectionOverlayStyle.colorArgb(box.inRegion)).copy(
                        alpha = DetectionOverlayStyle.alphaFor(
                            confidence = visible.confidence,
                            inRegion = box.inRegion,
                            stale = box.stale,
                        ),
                    ),
                    topLeft = Offset(visible.left * size.width, visible.top * size.height),
                    size = Size(visible.width * size.width, visible.height * size.height),
                    style = stroke,
                )
            }
        }
    }
}

@Composable
private fun CameraTitle(state: HomeUiState) {
    val camera = state.camera ?: return
    Text(camera.label.value, style = MaterialTheme.typography.titleMedium)
    Text(
        text = camera.sourceDescription,
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    Spacer(Modifier.height(8.dp))
}

@Composable
private fun VideoCard(
    state: HomeUiState,
    preview: @Composable (CameraProfile, (Int, Int) -> Unit) -> Unit,
) {
    val camera = state.camera
    // The card adopts the decoded frame aspect and resets it per camera, so a map
    // drawn on a 4:3 stream is never shown on a 16:9 box (Q-01). Until Media3
    // reports a size the card stays neutral and draws no boxes: 0..1 mapped onto
    // the wrong shape is worse than an empty overlay.
    var videoAspect by remember(camera?.id) { mutableStateOf<Float?>(null) }
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .aspectRatio(videoAspect ?: VideoAspect.Fallback)
            .clip(RoundedCornerShape(16.dp))
            .background(Color.Black)
            .testTag("video-card"),
    ) {
        when {
            camera == null -> EmptyPreview()
            state.stream is StreamUiState.Failed -> ErrorPreview(state.stream.kind)
            else -> preview(camera) { width, height ->
                videoAspect = VideoAspect.of(width, height)
            }
        }
        // Both layers use 0..1 *frame* space. The card is now the frame's shape,
        // so 0..1 covers the video itself and never the letterbox bars. The
        // blue map is painted first: it is the backdrop the green boxes are
        // judged against, and drawing it last would hide a person's feet.
        if (videoAspect != null) {
            ScopeOverlay(
                polygons = state.scopePolygons,
                fallback = state.scopeRegion,
                modifier = Modifier
                    .fillMaxSize()
                    .clipToBounds()
                    .testTag("scope-overlay"),
            )
            DetectionOverlay(
                boxes = state.detections,
                modifier = Modifier
                    .fillMaxSize()
                    .clipToBounds()
                    .testTag("detection-overlay"),
            )
        }
        if (state.stream is StreamUiState.Live) {
            LiveChip(modifier = Modifier.align(Alignment.TopStart).padding(12.dp))
        }
        if (state.demoMode) {
            Text(
                text = "DEMO",
                color = Color.White,
                style = MaterialTheme.typography.labelSmall,
                modifier = Modifier
                    .align(Alignment.TopEnd)
                    .padding(12.dp)
                    .background(Color.Black.copy(alpha = 0.55f), RoundedCornerShape(6.dp))
                    .padding(horizontal = 8.dp, vertical = 4.dp),
            )
        }
    }
}

@Composable
private fun LiveChip(modifier: Modifier = Modifier) {
    Row(
        modifier = modifier
            .clip(RoundedCornerShape(50))
            .background(Color.Black.copy(alpha = 0.55f))
            .padding(horizontal = 10.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier = Modifier
                .size(8.dp)
                .clip(CircleShape)
                .background(MaterialTheme.colorScheme.error),
        )
        Spacer(Modifier.size(6.dp))
        Text("LIVE", color = Color.White, style = MaterialTheme.typography.labelSmall)
    }
}

@Composable
private fun EmptyPreview() {
    Column(
        modifier = Modifier.fillMaxSize(),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Text("Belum ada kamera", color = Color.White, style = MaterialTheme.typography.titleMedium)
        Text(
            "Sambungkan CCTV warung untuk melihat status meja.",
            color = Color.White.copy(alpha = 0.7f),
            style = MaterialTheme.typography.bodySmall,
            textAlign = TextAlign.Center,
        )
    }
}

@Composable
private fun ErrorPreview(kind: StreamErrorKind) {
    Column(
        modifier = Modifier.fillMaxSize().padding(16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Text(kind.message, color = Color.White, style = MaterialTheme.typography.titleMedium)
        Text(
            if (kind.isNetworkProblem) {
                "Nyalakan Wi-Fi lokal, lalu coba lagi."
            } else {
                "Pastikan HP dan CCTV ada di Wi-Fi yang sama."
            },
            color = Color.White.copy(alpha = 0.7f),
            style = MaterialTheme.typography.bodySmall,
            textAlign = TextAlign.Center,
        )
    }
}

/**
 * Tells the user that the camera moved or the resolution changed. The polygons
 * are never moved automatically: a stale map would silently count the wrong
 * tables, so recalibration is an explicit action in Kelola kamera & meja.
 */
@Composable
private fun RecalibrationNotice(state: HomeUiState, onManageCameras: () -> Unit) {
    if (!state.needsRecalibration) return
    Column(modifier = Modifier.padding(top = 4.dp).testTag("recalibration-notice")) {
        Text(
            text = recalibrationText(state.viewChangedFraction),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.error,
        )
        TextButton(
            onClick = onManageCameras,
            modifier = Modifier.testTag("recalibration-action"),
        ) {
            Text("Buka peta meja")
        }
    }
}

/**
 * Wording for the recalibration banner.
 *
 * Rust now reports how much of the view grid changed, so the banner can say
 * "12% - likely lighting" instead of the same sentence for a lamp and for a
 * camera that was knocked off its bracket. The percentage is omitted when the
 * engine has not compared a frame yet.
 */
private fun recalibrationText(fraction: Float?): String {
    val base = "Peta meja perlu digambar ulang: kamera bergeser atau rasio video berubah."
    val suffix = " Poligon tidak digeser otomatis."
    if (fraction == null || fraction <= 0f) return base + suffix
    val percent = (fraction * 100f).roundToInt().coerceIn(1, 100)
    return "$base Perubahan pandangan $percent%.$suffix"
}

/**
 * Explains the reduced cadence instead of leaving the user to wonder why
 * detection is slower. Also names the action that restores the profile.
 */
@Composable
private fun SaverNotice(powerMode: HomePowerMode) {
    if (powerMode != HomePowerMode.Saver) return
    Text(
        text = "Mode hemat: deteksi lebih lambat. Periksa ulang perangkat di Pengaturan " +
            "untuk menaikkan profil.",
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(top = 4.dp).testTag("power-saver-note"),
    )
}

/**
 * Standing "you are offline" note, inline under the camera title.
 *
 * A phone off the warung Wi-Fi cannot reach any local camera, so this stays
 * visible for as long as the transport is cellular or absent. The transient
 * "Anda kembali online" note is a separate floating toast; see
 * [BackOnlineToast].
 */
@Composable
private fun ConnectivityBanner(state: HomeUiState) {
    AnimatedVisibility(
        visible = state.network != NetworkReach.WifiPrivate,
        enter = fadeIn() + expandVertically(),
        exit = fadeOut() + shrinkVertically(),
    ) {
        Text(
            text = if (state.network == NetworkReach.CellularOnly) {
                "Mode offline: pindah ke Wi-Fi warung untuk melihat kamera"
            } else {
                "Mode offline: Wi-Fi belum tersambung"
            },
            style = MaterialTheme.typography.labelLarge,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = 4.dp)
                .background(MaterialTheme.colorScheme.surfaceVariant, RoundedCornerShape(6.dp))
                .padding(horizontal = 10.dp, vertical = 6.dp)
                .testTag("offline-banner"),
        )
    }
}

/**
 * iPhone-style transient toast: a green card that drops in over the content
 * and leaves on its own.
 *
 * The display window is owned by the ViewModel ([HomeViewModel.justReconnected]
 * clears after 2.5 s), so recomposition can never restart the animation; this
 * composable only renders and animates the current flag.
 */
@Composable
private fun BackOnlineToast(visible: Boolean, modifier: Modifier = Modifier) {
    AnimatedVisibility(
        visible = visible,
        modifier = modifier,
        enter = slideInVertically(initialOffsetY = { -it }) + fadeIn(),
        exit = slideOutVertically(targetOffsetY = { -it }) + fadeOut(),
    ) {
        Text(
            text = "Anda kembali online",
            style = MaterialTheme.typography.labelLarge,
            color = Color(0xFF0B3D1E),
            modifier = Modifier
                .padding(horizontal = 12.dp, vertical = 8.dp)
                .shadow(elevation = 6.dp, shape = RoundedCornerShape(14.dp))
                .background(Color(0xFFB8F0C6), RoundedCornerShape(14.dp))
                .padding(horizontal = 16.dp, vertical = 10.dp)
                .testTag("back-online-banner"),
        )
    }
}

@Composable
private fun StatusText(state: HomeUiState) {
    val text = when (val stream = state.stream) {
        StreamUiState.Idle -> if (state.hasCamera) "Belum terhubung" else "Belum ada kamera"
        StreamUiState.Connecting -> "Menghubungkan ke kamera…"
        is StreamUiState.Live -> {
            val updated = state.lastUpdatedMillis?.let(TimeFormat::clock)
            if (updated == null) "● Terhubung" else "● Terhubung · diperbarui $updated"
        }
        is StreamUiState.Reconnecting -> {
            val seconds = (stream.nextRetryInMs / 1_000L).coerceAtLeast(1L)
            "Menyambung ulang (percobaan ${stream.attempt}, ${seconds} dtk)…"
        }
        is StreamUiState.Failed -> stream.kind.message
    }
    Text(
        text = text,
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.testTag("stream-status"),
    )
}

@Composable
private fun Totals(state: HomeUiState, stacked: Boolean = false) {
    val summary = state.summary
    if (stacked) {
        CountCard("Kosong", summary?.available, Modifier.fillMaxWidth())
        Spacer(Modifier.height(12.dp))
        CountCard("Terisi", summary?.occupied, Modifier.fillMaxWidth())
    } else {
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            CountCard("Kosong", summary?.available, Modifier.weight(1f))
            CountCard("Terisi", summary?.occupied, Modifier.weight(1f))
        }
    }
    Spacer(Modifier.height(8.dp))
    UnknownNote(state, summary)
}

@Composable
private fun CountCard(label: String, value: Int?, modifier: Modifier = Modifier) {
    Card(
        modifier = modifier.testTag("count-$label"),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceVariant),
    ) {
        Column(
            modifier = Modifier.fillMaxWidth().padding(vertical = 16.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Crossfade(targetState = value, label = "count-$label") { shown ->
                Text(
                    text = shown?.toString() ?: "—",
                    fontSize = 40.sp,
                    fontWeight = FontWeight.SemiBold,
                    style = TextStyle(fontFeatureSettings = "tnum"),
                )
            }
            Text(label, style = MaterialTheme.typography.bodyMedium)
        }
    }
}

@Composable
private fun UnknownNote(state: HomeUiState, summary: TableSummary?) {
    val unknown = summary != null && summary.unknown > 0
    val text = when {
        unknown -> "${summary.unknown} meja tidak terpantau"
        state.stream is StreamUiState.Connecting -> "Menghubungkan ke kamera…"
        summary == null -> "Status meja belum tersedia"
        else -> null
    }
    if (text == null) return
    Text(
        text = text,
        style = MaterialTheme.typography.bodySmall,
        color = if (unknown) MaterialTheme.colorScheme.tertiary else MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.testTag("unknown-note"),
    )
}
@Composable
private fun PrimaryActions(
    state: HomeUiState,
    onScan: () -> Unit,
    onRetry: () -> Unit,
    onReconnect: () -> Unit,
) {
    if (state.stream is StreamUiState.Failed) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button(onClick = onReconnect, enabled = !state.reconnecting, modifier = Modifier.weight(1f).height(56.dp).testTag("reconnect-camera")) {
                Text("Sambung ulang")
            }
            Button(onClick = onRetry, modifier = Modifier.weight(1f).height(56.dp)) {
                Text("Coba lagi")
            }
            Button(
                onClick = onScan,
                modifier = Modifier.weight(1f).height(56.dp).testTag("scan-button"),
            ) {
                Text("Scan ulang")
            }
        }
        return
    }
    Button(
        onClick = if (state.stream is StreamUiState.Live) onReconnect else onScan,
        enabled = !state.reconnecting,
        modifier = Modifier.fillMaxWidth().height(56.dp).testTag("scan-button"),
    ) {
        Text(if (state.stream is StreamUiState.Live) "Reload" else "Scan CCTV")
    }
    if (state.demoMode) {
        Text(
            text = "Mode demo: belum ada frame kamera nyata.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(top = 4.dp),
        )
    }
}

@Composable
private fun OverlayMenu(
    onManageCameras: () -> Unit,
    onOpenSettings: () -> Unit,
    onLogout: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var expanded by remember { mutableStateOf(false) }
    Box(modifier = modifier) {
        IconButton(onClick = { expanded = true }) {
            Icon(Icons.Filled.MoreVert, contentDescription = "Menu lain")
        }
        DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
            DropdownMenuItem(
                text = { Text("Kelola kamera & meja") },
                onClick = { expanded = false; onManageCameras() },
            )
            DropdownMenuItem(
                text = { Text("Sinkronisasi server") },
                onClick = { expanded = false; onOpenSettings() },
            )
            DropdownMenuItem(
                text = { Text("Keluar") },
                onClick = { expanded = false; onLogout() },
            )
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ScanSheet(
    state: HomeUiState,
    scanState: ScanUiState,
    onOpenCamera: (CameraId) -> Unit,
    onRetryScan: () -> Unit,
    onManageCameras: () -> Unit,
    onDismiss: () -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheetState) {
        ScanSheetBody(
            state = state,
            scanState = scanState,
            onOpenSaved = { camera -> onOpenCamera(camera.id) },
            onRetryScan = onRetryScan,
            onManageCameras = onManageCameras,
        )
        Spacer(Modifier.height(24.dp))
    }
}
@Composable
internal fun ScanSheetBody(
    state: HomeUiState,
    scanState: ScanUiState,
    onOpenSaved: (CameraProfile) -> Unit,
    onRetryScan: () -> Unit,
    onManageCameras: () -> Unit,
) {
    Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp)) {
        Text("Scan CCTV", style = MaterialTheme.typography.titleLarge)
        Text(
            "Pilih kamera yang tersimpan. Satu kamera aktif dalam satu waktu.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Spacer(Modifier.height(12.dp))
        DiscoveryStatus(scanState, onRetryScan, onManageCameras)
        val discovered = (scanState as? ScanUiState.Results)?.rows.orEmpty()
        val savedInRows = discovered.filter { it.alreadySaved }
            .map { it.deviceId?.value ?: "${it.host}:${it.port}" }
            .toSet()
        val savedElsewhere = state.monitoringCameras.filter { camera ->
            val rtsp = camera.source as? CameraSource.Rtsp
            val identity = camera.deviceId?.value ?: rtsp?.let { "${it.host}:${it.port}" }
            identity == null || identity !in savedInRows
        }
        if (savedElsewhere.isNotEmpty()) {
            Spacer(Modifier.height(12.dp))
            Text("Kamera tersimpan", style = MaterialTheme.typography.labelLarge)
            savedElsewhere.forEach { camera ->
                SavedCameraRow(camera = camera, onClick = { onOpenSaved(camera) })
            }
        }
        if (discovered.isNotEmpty()) {
            Spacer(Modifier.height(12.dp))
            Text("Ditemukan di Wi-Fi", style = MaterialTheme.typography.labelLarge)
            discovered.forEach { row ->
                val saved = state.monitoringCameras.firstOrNull { camera ->
                    val rtsp = camera.source as? CameraSource.Rtsp
                    val identity = camera.deviceId?.value
                        ?: rtsp?.let { "${it.host}:${it.port}" }
                    row.alreadySaved && identity != null &&
                        identity == (row.deviceId?.value ?: "${row.host}:${row.port}")
                }
                DiscoveredRow(row = row, saved = saved, onOpenSaved = onOpenSaved, onManageCameras = onManageCameras)
            }
        }
        if (savedElsewhere.isEmpty() && discovered.isEmpty()) {
            Spacer(Modifier.height(12.dp))
            Text(
                "Belum ada kamera tersimpan.",
                style = MaterialTheme.typography.bodyMedium,
            )
            Button(onClick = onManageCameras, modifier = Modifier.fillMaxWidth()) {
                Text("Tambah kamera")
            }
        } else {
            Spacer(Modifier.height(8.dp))
            TextButton(onClick = onManageCameras, modifier = Modifier.fillMaxWidth()) {
                Text("Kelola kamera & meja")
            }
        }
    }
}

@Composable
private fun DiscoveryStatus(
    scanState: ScanUiState,
    onRetryScan: () -> Unit,
    onManageCameras: () -> Unit,
) {
    when (scanState) {
        ScanUiState.Idle -> Unit
        ScanUiState.Scanning -> Row(verticalAlignment = Alignment.CenterVertically) {
            CircularProgressIndicator(
                modifier = Modifier.size(18.dp).testTag("scan-progress"),
                strokeWidth = 2.dp,
            )
            Spacer(Modifier.size(10.dp))
            Text("Mencari kamera di Wi-Fi ini...", style = MaterialTheme.typography.bodyMedium)
        }
        ScanUiState.NoWifi -> Column(modifier = Modifier.testTag("scan-no-wifi")) {
            Text("Sambungkan ke Wi-Fi dulu", style = MaterialTheme.typography.titleSmall)
            Text(
                "Scan hanya berjalan di jaringan lokal; data seluler tidak dipakai.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            TextButton(onClick = onManageCameras) { Text("Tambah manual") }
        }
        is ScanUiState.Results -> Column {
            if (scanState.fromCache) {
                Text(
                    "Hasil cache dari scan terakhir.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.testTag("scan-from-cache"),
                )
            }
            if (scanState.isEmpty) {
                Column(modifier = Modifier.testTag("scan-empty")) {
                    Text("Tidak ada kamera ditemukan.", style = MaterialTheme.typography.bodyMedium)
                    TextButton(onClick = onRetryScan, modifier = Modifier.testTag("scan-retry")) {
                        Text("Cari lagi")
                    }
                }
            }
        }
        is ScanUiState.Failed -> Column(modifier = Modifier.testTag("scan-failed")) {
            Text(scanState.message, style = MaterialTheme.typography.bodyMedium)
            TextButton(onClick = onRetryScan) { Text("Cari lagi") }
        }
    }
}

@Composable
private fun SavedCameraRow(camera: CameraProfile, onClick: () -> Unit) {
    Card(
        onClick = onClick,
        modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
    ) {
        Column(modifier = Modifier.fillMaxWidth().padding(16.dp)) {
            Text(camera.label.value, style = MaterialTheme.typography.titleMedium)
            Text(
                text = camera.sourceDescription,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun DiscoveredRow(
    row: ScanRow,
    saved: CameraProfile?,
    onOpenSaved: (CameraProfile) -> Unit,
    onManageCameras: () -> Unit,
) {
    Card(
        onClick = {
            if (saved != null) onOpenSaved(saved) else onManageCameras()
        },
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 4.dp)
            .testTag("discovered-${row.endpoint}"),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(saved?.label?.value ?: row.endpoint, style = MaterialTheme.typography.titleMedium)
                Text(
                    text = saved?.sourceDescription ?: row.subtitle,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            if (!row.alreadySaved) {
                Text("Baru", style = MaterialTheme.typography.labelMedium)
            }
        }
    }
}

