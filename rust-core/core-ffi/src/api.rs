//! The object Kotlin actually calls.
//!
//! Locking rules:
//! - `lifecycle` serialises `start`/`stop`; `push_frame` never holds it.
//! - No listener is ever invoked while [`StateInner`] or a detector is locked.
//!   Events are collected under the lock, guards are dropped, then listeners
//!   run, so a slow listener cannot stall inference or shutdown.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use ai_engine::{Detector, DetectorConfig, RgbFrame};
use spatial_engine::{
    Anchor, DebounceConfig, Detection, FrameSize, PixelBox, TableConfigSet, ViewSignature,
};

use crate::error::EngineError;
use crate::observability;
use crate::panic_guard::guard;
use crate::runtime::{Watchdog, FRAME_STALE_AFTER};
use crate::state::{
    lock, millis, percentile_ms, record_inference_sample, resident_set_kb, SharedState, StateInner,
};
use crate::types::{
    AnalysisRegion, DetectionBox, EngineConfig, EngineEvent, EngineHealth, StreamStatus,
    TableEvent, TableSnapshot,
};

const MIN_INFERENCE_FPS: f64 = 0.5;
/// Ceiling for a caller-requested inference rate.
///
/// The product needs 2-5 FPS, but a 4 GB phone may be asked for 10-15 or 24
/// FPS during a benchmark (`docs/add-feature.md` "hard test"). Capping at 10
/// silently made those runs impossible, so the boundary now allows the
/// documented benchmark ceiling and leaves the real cost to the sampler.
const MAX_INFERENCE_FPS: f64 = 24.0;
const MAX_DEBOUNCE_MS: u64 = 60_000;
/// Hard ceiling for a caller-selected ORT thread count.
const MAX_INTRA_THREADS: u32 = 4;
/// Longest camera identifier accepted at the FFI boundary.
const MAX_CAMERA_ID_LEN: usize = 64;
/// Slack applied to the inference schedule so an independent producer timer
/// cannot cause a drop.
///
/// Kotlin captures on its own `delay` timer while the Rust sampler gates on
/// `last_inference_at`. Two independent timers of the same period never agree
/// exactly: a frame that arrives 1-2 ms early was counted as `frames_dropped`
/// even though the detector was idle, which inflated the drop count by ~11%
/// during the 30-minute soak. A tenth of the interval (<= 50 ms at the 2 FPS
/// operating rate) absorbs scheduler jitter without letting a 24 FPS stream
/// bypass the requested cap.
const SCHEDULE_SLACK_FRACTION: f64 = 0.1;
/// Upper bound for [`SCHEDULE_SLACK_FRACTION`]; at 1 FPS a 10% slack would be
/// 100 ms, which is more than a slow phone should ever gain.
const MAX_SCHEDULE_SLACK: Duration = Duration::from_millis(50);
/// Largest `min_box_px` the FFI accepts, mirroring
/// [`ai_engine::postprocess::MAX_MIN_SIDE_PX`].
///
/// Kept as an integer here because the FFI field is pixels; a test asserts the
/// two bounds agree, so the decoder cannot become stricter than the boundary
/// that is supposed to describe it.
const MAX_MIN_BOX_PX: u32 = 512;
/// Smallest model input side the FFI accepts, mirroring
/// [`ai_engine::detector::DetectorConfig::validate`].
const MIN_INPUT_SIZE: u32 = 32;
/// Largest model input side the FFI accepts, mirroring the decoder bound.
const MAX_INPUT_SIZE: u32 = 1280;

/// Clamp a requested inference rate into the accepted band.
///
/// `NaN` and infinities cannot produce a sane `Duration`, so they fall back to
/// the minimum instead of panicking in `from_secs_f64`.
fn clamp_inference_fps(requested: f64) -> f64 {
    if requested.is_finite() {
        requested.clamp(MIN_INFERENCE_FPS, MAX_INFERENCE_FPS)
    } else {
        MIN_INFERENCE_FPS
    }
}

/// Resolve the session thread count.
///
/// `0` keeps the phone-friendly default. Any other value is clamped to
/// `1..=MAX_INTRA_THREADS`: an exported config cannot ask for more threads than
/// the phone should give one detector.
fn resolve_intra_threads(requested: u32) -> usize {
    if requested == 0 {
        ai_engine::detector::default_intra_threads()
    } else {
        usize::try_from(requested.clamp(1, MAX_INTRA_THREADS)).unwrap_or(1)
    }
}

/// Parse the optional anchor name, rejecting typos instead of pretending they
/// meant the centre. The error names the field and the accepted values so an
/// operator can fix a preset without reading Rust source.
fn resolve_anchor(value: Option<&str>) -> Result<Anchor, EngineError> {
    match value {
        None => Ok(Anchor::default()),
        Some(name) => Anchor::parse(name).ok_or_else(|| EngineError::Config {
            reason: format!(
                "anchor must be one of center, bottom_center, foot_with_fallback; got {name:?}"
            ),
        }),
    }
}

/// Keep the crate's specific reason instead of the generic user message.
///
/// [`EngineError::from`] maps `AiError::Config` to a fixed sentence, which is
/// right for a UI but useless for whoever has to fix a preset. This path only
/// runs when the caller asked for a value, so it can say which field failed.
fn ai_config_reason(error: ai_engine::AiError) -> String {
    match error {
        ai_engine::AiError::Config { reason } => reason,
        other => other.user_message().to_string(),
    }
}

/// Turn the FFI settings into detector settings, rejecting values it cannot honour.
///
/// `None` keeps the detector default, so a caller that never sets these behaves
/// exactly as it did before they existed. Nothing is clamped silently: a preset
/// that is out of range becomes [`EngineError::Config`] naming the field, which
/// is what lets the app show "ambang tidak valid" instead of shipping a session
/// that quietly detects differently from the setting the user picked.
fn resolve_detector_config(config: &EngineConfig) -> Result<DetectorConfig, EngineError> {
    let mut resolved = DetectorConfig {
        intra_threads: resolve_intra_threads(config.intra_threads),
        ..DetectorConfig::default()
    };

    if let Some(confidence) = config.confidence_threshold {
        if !(0.0..=1.0).contains(&confidence) {
            return Err(EngineError::Config {
                reason: format!("confidence_threshold must be in 0..=1, got {confidence}"),
            });
        }
        resolved.confidence_threshold = confidence;
    }

    if let Some(iou) = config.iou_threshold {
        if !(0.0..=1.0).contains(&iou) {
            return Err(EngineError::Config {
                reason: format!("iou_threshold must be in 0..=1, got {iou}"),
            });
        }
        resolved.iou_threshold = iou;
    }

    if let Some(min_box_px) = config.min_box_px {
        if min_box_px > MAX_MIN_BOX_PX {
            return Err(EngineError::Config {
                reason: format!("min_box_px must be in 0..={MAX_MIN_BOX_PX}, got {min_box_px}"),
            });
        }
        // Bounded by `MAX_MIN_BOX_PX`, so the cast cannot lose precision.
        resolved.filter.min_side_px = min_box_px as f32;
    }

    if let Some(input_size) = config.input_size {
        // Mirror the decoder bounds here so the error names the field the
        // caller set instead of surfacing a generic `AiError::Config` later.
        if !(MIN_INPUT_SIZE..=MAX_INPUT_SIZE).contains(&input_size) {
            return Err(EngineError::Config {
                reason: format!(
                    "input_size must be in {MIN_INPUT_SIZE}..={MAX_INPUT_SIZE}, got {input_size}"
                ),
            });
        }
        if !input_size.is_multiple_of(32) {
            return Err(EngineError::Config {
                reason: format!("input_size must be a multiple of 32, got {input_size}"),
            });
        }
        resolved.input_size = input_size;
    }

    // The decoder owns the last word on what is usable: input size, thread
    // budget, aspect bounds. Re-validating here keeps the two layers from
    // drifting, while still reporting the specific reason.
    resolved.validate().map_err(|error| EngineError::Config {
        reason: ai_config_reason(error),
    })
}

/// Reject a requested input size the loaded model cannot actually run.
///
/// `Detector::from_file` lets a static export win, which is right (a 416 model
/// must never be fed 640 tensors). The consequence is that an explicit
/// `input_size` can be impossible to honour; returning [`EngineError::Config`]
/// keeps the promise made by `confidence_threshold`, where a preset that cannot
/// be applied is an error rather than a session that silently detects
/// differently from the setting the user picked.
fn honoured_input_size(requested: Option<u32>, resolved: u32) -> Result<(), EngineError> {
    match requested {
        Some(wanted) if wanted != resolved => Err(EngineError::Config {
            reason: format!(
                "input_size {wanted} cannot be honoured: the model declares a static {resolved} input"
            ),
        }),
        _ => Ok(()),
    }
}

/// Whether a frame is due, allowing for a producer timer that fires early.
///
/// The slack is a tenth of the configured interval, capped at
/// [`MAX_SCHEDULE_SLACK`]. It never changes the long-run rate: a producer that
/// keeps firing early still gets one inference per effective interval because
/// `last_inference_at` is reset on every attempt.
fn frame_is_due(last: Option<Instant>, interval: Duration) -> bool {
    let Some(last) = last else {
        return true;
    };
    due_after_slack(last.elapsed(), interval)
}

/// Pure deadline check used by [`frame_is_due`] and its tests.
fn due_after_slack(elapsed: Duration, interval: Duration) -> bool {
    let slack = interval
        .mul_f64(SCHEDULE_SLACK_FRACTION)
        .min(MAX_SCHEDULE_SLACK);
    elapsed + slack >= interval
}

/// Receives engine events. Implemented on the Kotlin side.
///
/// Calls arrive on the thread that called [`Engine::push_frame`],
/// `start`, `stop`, or the watchdog thread. A listener must not call back into
/// the engine synchronously.
#[uniffi::export(foreign)]
pub trait EngineListener: Send + Sync {
    /// One event, in the order it happened.
    fn on_event(&self, event: EngineEvent);
}

/// Occupancy engine exposed to Kotlin.
#[derive(uniffi::Object)]
pub struct Engine {
    shared: SharedState,
    detector: Mutex<Option<Detector>>,
    watchdog: Mutex<Option<Watchdog>>,
    listeners: Mutex<Vec<Arc<dyn EngineListener>>>,
    lifecycle: Mutex<()>,
    /// Serialises state transitions with their listener publication so an
    /// event can never be delivered after stop has announced idle.
    emit: Mutex<()>,
    running: Arc<AtomicBool>,
    /// Incremented for every new session. A frame that started under an older
    /// generation must not mutate the next camera's state.
    generation: Arc<AtomicU64>,
    self_reference: OnceLock<Weak<Engine>>,
}

#[uniffi::export]
impl Engine {
    /// Create a stopped engine.
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        let log_dir = std::env::var_os("CCTV_LOG_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("cctv-stream-logs"));
        observability::init(&log_dir, "cctv-stream");
        let engine = Arc::new(Self {
            shared: SharedState::default(),
            detector: Mutex::new(None),
            watchdog: Mutex::new(None),
            listeners: Mutex::new(Vec::new()),
            lifecycle: Mutex::new(()),
            emit: Mutex::new(()),
            running: Arc::new(AtomicBool::new(false)),
            generation: Arc::new(AtomicU64::new(0)),
            self_reference: OnceLock::new(),
        });
        let _ = engine.self_reference.set(Arc::downgrade(&engine));
        engine
    }

    /// Load ONNX Runtime and the model, then accept frames.
    ///
    /// Fails with [`EngineError::AlreadyRunning`] if the engine is already
    /// running. A failed start leaves the engine stopped.
    pub fn start(&self, config: EngineConfig) -> Result<(), EngineError> {
        guard(|| self.start_inner(config))
    }

    /// Stop the watchdog and release the model. Safe to call when stopped.
    pub fn stop(&self) -> Result<(), EngineError> {
        guard(|| self.stop_inner())
    }

    /// Replace the table configuration while running or stopped.
    ///
    /// Every table becomes `unknown`; the next frame decides again. Rejected
    /// JSON leaves the previous configuration untouched.
    pub fn set_tables(&self, tables_json: String) -> Result<(), EngineError> {
        guard(|| {
            let now = self.session_time();
            let debounce = self.debounce();
            let generation = self.generation.load(Ordering::Acquire);
            let running = self.running.load(Ordering::Acquire);
            let already_connected = {
                let mut state = lock(&self.shared.inner);
                // Read the status before `install_tables`: the install always
                // parks the session at `Connecting` for the fresh map.
                let was_connected = running && state.stream == StreamStatus::Connected;
                state.install_tables(&tables_json, debounce, now)?;
                if !running {
                    state.stream = StreamStatus::Idle;
                } else if was_connected {
                    // The transport never went down. Keep it `Connected` and
                    // revive the new machines that `install_tables` froze;
                    // their `available` events are discarded so every table
                    // stays `unknown` until a frame really observes it.
                    state.stream = StreamStatus::Connected;
                    state.unfreeze_stream(now);
                }
                was_connected
            };
            // A map saved while the stream is already connected must not
            // publish `Connecting`: nothing about the transport changed, and
            // the UI would flash a reconnect banner on every polygon save.
            if running && !already_connected {
                self.publish_stream_checked(generation, StreamStatus::Connecting);
            }
            Ok(())
        })
    }

    /// Subscribe a listener. Subscriptions survive `stop`/`start`.
    pub fn subscribe(&self, listener: Arc<dyn EngineListener>) {
        lock(&self.listeners).push(listener);
    }

    /// Change the inference rate of a running session without restarting it.
    ///
    /// Kotlin throttles its frame pump when the phone gets hot or runs low on
    /// memory. Restarting the session to apply the lower rate would drop the
    /// map, invalidate in-flight frames and announce a new `Connecting`; this
    /// setter only moves the sampler deadline. The new interval is measured
    /// from the last inference, so a rate increase cannot make a frame that
    /// was already due fire twice, and a decrease takes effect on the next
    /// frame. The value reported by [`Engine::health`] follows immediately.
    pub fn set_inference_fps(&self, inference_fps: f64) -> Result<(), EngineError> {
        guard(|| {
            let interval = Duration::from_secs_f64(1.0 / clamp_inference_fps(inference_fps));
            let generation = self.generation.load(Ordering::Acquire);
            let mut state = lock(&self.shared.inner);
            if !self.is_current_locked(generation, &state) {
                return Err(EngineError::NotRunning);
            }
            state.inference_interval = interval;
            Ok(())
        })
    }

    /// Change the confidence and NMS IoU thresholds of a running session.
    ///
    /// This is the Q-05 knob the device needs: a preset can be re-applied
    /// without restarting the engine, so the map, debounce timers and stream
    /// stay up. Only the decode floor moves; the loaded graph and the thread
    /// budget are untouched, so the change takes effect on the next analysed
    /// frame.
    ///
    /// An out-of-range value is [`EngineError::Config`] naming the field and
    /// leaves both thresholds as they were. `NotRunning` means no model is
    /// loaded; there is nothing to retune before a session starts.
    pub fn set_detection_thresholds(
        &self,
        confidence_threshold: f32,
        iou_threshold: f32,
    ) -> Result<(), EngineError> {
        guard(|| {
            let generation = self.generation.load(Ordering::Acquire);
            // Same lock order as `push_frame`: confirm the session, then take
            // the detector. Taking the detector first would deadlock against
            // an inference that already holds it and then wants the state.
            if !self.is_current(generation) {
                return Err(EngineError::NotRunning);
            }
            let mut detector = lock(&self.detector);
            let Some(detector) = detector.as_mut() else {
                return Err(EngineError::NotRunning);
            };
            detector
                .set_thresholds(confidence_threshold, iou_threshold)
                .map_err(|error| EngineError::Config {
                    reason: ai_config_reason(error),
                })
        })
    }

    /// Remove every listener.
    pub fn clear_listeners(&self) {
        lock(&self.listeners).clear();
    }

    /// Analyse one RGB frame.
    ///
    /// `rgb` must be packed RGB888 with `width * height * 3` bytes. Frames
    /// arriving faster than the configured inference rate are counted and
    /// still drive stream health, but only sampled frames run inference.
    pub fn push_frame(
        &self,
        width: u32,
        height: u32,
        rgb: Vec<u8>,
    ) -> Result<Vec<TableEvent>, EngineError> {
        guard(|| self.push_frame_inner(width, height, &rgb))
    }

    /// Tell the engine that the caller's RTSP connection failed.
    ///
    /// Kotlin owns the preview connection; this keeps health and table status
    /// honest when the camera drops without a frame ever arriving.
    pub fn report_stream_error(&self, status: StreamStatus) -> Result<(), EngineError> {
        guard(|| {
            if matches!(status, StreamStatus::Connected | StreamStatus::Idle) {
                return Err(EngineError::Config {
                    reason: "report_stream_error expects a failure status".to_string(),
                });
            }
            let generation = self.generation.load(Ordering::Acquire);
            if !self.is_current(generation) {
                return Err(EngineError::NotRunning);
            }

            let events = {
                let mut state = lock(&self.shared.inner);
                if !self.is_current_locked(generation, &state) {
                    return Err(EngineError::NotRunning);
                }
                self.shared
                    .counters
                    .reconnect_failures
                    .fetch_add(1, Ordering::Relaxed);
                let now = state
                    .started_at
                    .map_or(Duration::ZERO, |started| started.elapsed());
                let events = state.mark_stream_down(status, now);
                state.apply_events(&events);
                events
            };
            observability::log_stream_failure(status.as_str());
            let _emit = lock(&self.emit);
            if self.is_current(generation) && self.stream_is(status) {
                self.dispatch(&EngineEvent::Stream { status });
                for event in &events {
                    self.dispatch(&EngineEvent::Table {
                        event: event.clone(),
                    });
                }
            }
            Ok(())
        })
    }

    /// Current health snapshot.
    pub fn health(&self) -> Result<EngineHealth, EngineError> {
        guard(|| self.health_inner())
    }

    /// Latest debounced table snapshots owned by Rust.
    ///
    /// Empty before [`Engine::set_tables`]. Kotlin maps these to display rows
    /// and must not re-derive status or person counts.
    pub fn tables(&self) -> Result<Vec<TableSnapshot>, EngineError> {
        guard(|| Ok(lock(&self.shared.inner).table_snapshots()))
    }

    /// Normalised person boxes from the last analysed frame.
    ///
    /// Empty before the first successful inference and after the stream goes
    /// down, so a dead camera never leaves stale boxes on screen.
    pub fn last_detections(&self) -> Result<Vec<DetectionBox>, EngineError> {
        guard(|| Ok(lock(&self.shared.inner).detection_payload()))
    }

    /// Scope the user mapped for analysis, in normalised `0..=1` coordinates.
    ///
    /// The overlay draws this as the blue outline that bounds the detection
    /// overlay, and every [`DetectionBox`] reports whether the person inside it
    /// is within this scope (`in_region`). `None` before
    /// [`Engine::set_tables`] and when the mapping holds no table: nothing is
    /// watched then, so a scope covering the whole frame would be a lie.
    ///
    /// Derived from the hand-drawn table polygons, never from the detector:
    /// in the app the user maps the tables once, and a development clip drawn
    /// by code is only a stand-in for that same map (Q-13 in
    /// `docs/detection-quality-todo.md`).
    pub fn analysis_region(&self) -> Result<Option<AnalysisRegion>, EngineError> {
        guard(|| Ok(lock(&self.shared.inner).region_payload()))
    }
}

impl Engine {
    fn start_inner(&self, config: EngineConfig) -> Result<(), EngineError> {
        let _lifecycle = lock(&self.lifecycle);
        if self.running.load(Ordering::Acquire) {
            return Err(EngineError::AlreadyRunning);
        }

        match self.start_session(config) {
            Ok(()) => {
                // Flip `running` while holding `emit` so no frame can publish
                // `connected` before the UI hears `connecting`.
                let _emit = lock(&self.emit);
                self.running.store(true, Ordering::Release);
                self.dispatch(&EngineEvent::Stream {
                    status: StreamStatus::Connecting,
                });
                Ok(())
            }
            Err(error) => {
                let _ = lock(&self.watchdog).take();
                lock(&self.detector).take();
                *lock(&self.shared.inner) = StateInner::default();
                self.shared.counters.reset();
                Err(error)
            }
        }
    }

    fn start_session(&self, config: EngineConfig) -> Result<(), EngineError> {
        validate_camera_id(&config.camera_id)?;

        if config.model_path.trim().is_empty() {
            return Err(EngineError::Config {
                reason: "model path must not be empty".to_string(),
            });
        }

        let tables = TableConfigSet::from_json(&config.tables_json)?;
        if tables.is_empty() {
            return Err(EngineError::Config {
                reason: "at least one table is required".to_string(),
            });
        }

        // Validated before ONNX Runtime is touched: a bad preset is a
        // configuration problem, not a missing library, and the app must be
        // able to tell those apart (Q-05).
        let detector_config = resolve_detector_config(&config)?;
        let anchor = resolve_anchor(config.anchor.as_deref())?;

        ai_engine::configure_library_path(&config.onnx_runtime_path)?;

        // One worker pool per session, capped for phones: ONNX Runtime's
        // default of one thread per core oversubscribes a low-end device and
        // steals CPU from whatever app the user opens next to monitoring.
        let detector = Detector::from_file(&config.model_path, detector_config)?;
        // A static `[1, 3, H, W]` export overrides the configured size. That is
        // correct for the tensor, but it would make an explicit `input_size`
        // look honoured while the model ran at a different resolution, so a
        // mismatch is reported instead of hidden.
        honoured_input_size(config.input_size, detector.config().input_size)?;
        let debounce = DebounceConfig::new(Duration::from_millis(
            config.debounce_ms.min(MAX_DEBOUNCE_MS),
        ));
        let inference_fps = clamp_inference_fps(config.inference_fps);
        let now = Instant::now();

        // A new session invalidates every frame still in flight for the old one.
        self.generation.fetch_add(1, Ordering::AcqRel);

        {
            let mut state = lock(&self.shared.inner);
            *state = StateInner::default();
            state.begin_session(now);
            state.camera_id = config.camera_id.clone();
            state.model_ready = true;
            state.anchor = anchor;
            state.inference_interval = Duration::from_secs_f64(1.0 / inference_fps);
            state.install_tables(&config.tables_json, debounce, Duration::ZERO)?;
            self.shared.counters.reset();
        }
        *lock(&self.detector) = Some(detector);

        let on_stale = self.stale_callback();
        let watchdog = Watchdog::spawn(self.shared.clone(), Arc::clone(&self.running), on_stale)?;
        *lock(&self.watchdog) = Some(watchdog);
        observability::log_engine_started(
            self.generation.load(Ordering::Acquire),
            &config.camera_id,
        );
        Ok(())
    }

    fn stale_callback(&self) -> Arc<dyn Fn(StreamStatus, Vec<TableEvent>) + Send + Sync> {
        let weak = self.self_reference.get().cloned().unwrap_or_default();
        Arc::new(move |status: StreamStatus, events: Vec<TableEvent>| {
            if let Some(engine) = weak.upgrade() {
                engine.publish_stale(status, &events);
            }
        })
    }

    /// Publish a watchdog transition unless a newer frame already recovered.
    ///
    /// The watchdog mutates state before calling back, so by the time `emit`
    /// is acquired a frame may have promoted the stream back to `connected`.
    /// In that case the timeout event is stale and must be dropped; otherwise
    /// the UI would show `timeout` after `connected`.
    fn publish_stale(&self, status: StreamStatus, events: &[TableEvent]) {
        let _emit = lock(&self.emit);
        {
            let state = lock(&self.shared.inner);
            if !self.running.load(Ordering::Acquire) || state.stream != status {
                return;
            }
        }
        self.dispatch(&EngineEvent::Stream { status });
        for event in events {
            self.dispatch(&EngineEvent::Table {
                event: event.clone(),
            });
        }
    }

    fn stop_inner(&self) -> Result<(), EngineError> {
        let _lifecycle = lock(&self.lifecycle);
        if !self.running.swap(false, Ordering::AcqRel) {
            return Ok(());
        }

        let stop_result = lock(&self.watchdog)
            .take()
            .map_or(Ok(()), |mut watchdog| watchdog.stop());

        lock(&self.detector).take();

        let events = {
            let mut state = lock(&self.shared.inner);
            state.model_ready = false;
            let now = state
                .started_at
                .map_or(Duration::ZERO, |started| started.elapsed());
            let events = state.mark_stream_down(StreamStatus::Idle, now);
            state.apply_events(&events);
            events
        };

        // Invalidate frames that were still in flight for this session before
        // announcing `idle`; their generation check will now fail.
        self.generation.fetch_add(1, Ordering::AcqRel);
        {
            let _emit = lock(&self.emit);
            self.publish_stream(StreamStatus::Idle);
            self.publish_tables(&events);
        }
        stop_result
    }

    fn push_frame_inner(
        &self,
        width: u32,
        height: u32,
        rgb: &[u8],
    ) -> Result<Vec<TableEvent>, EngineError> {
        if !self.running.load(Ordering::Acquire) {
            return Err(EngineError::NotRunning);
        }
        let generation = self.generation.load(Ordering::Acquire);

        let frame = FrameSize::new(width, height).ok_or_else(|| EngineError::Frame {
            reason: "width and height must be non-zero".to_string(),
        })?;
        let rgb_frame = RgbFrame::new(width, height, rgb)?;
        let now = self.session_time();

        // The generation check shares the lock with `last_frame_at`: a frame
        // that outlived its session must not make the next camera look alive.
        {
            let mut state = lock(&self.shared.inner);
            if !self.is_current_locked(generation, &state) {
                return Err(EngineError::NotRunning);
            }
            state.last_frame_at = Some(Instant::now());
        }
        self.shared
            .counters
            .frames_in
            .fetch_add(1, Ordering::Relaxed);

        // Hold the detector lock across the sampling check, inference, and the
        // resulting state update. Two callers therefore cannot interleave
        // inference results out of order. The guard is dropped before listeners
        // run, so a slow listener cannot stall the next frame.
        let mut detector_guard = lock(&self.detector);
        let Some(detector) = detector_guard.as_mut() else {
            return Err(EngineError::NotRunning);
        };

        let due = {
            let state = lock(&self.shared.inner);
            self.is_current_locked(generation, &state)
                && frame_is_due(state.last_inference_at, state.inference_interval)
        };
        if !due {
            // A frame that the rate sampler skipped is reported, not hidden:
            // `frames_in - frames_sampled` must stay explainable when a stream
            // delivers 24 FPS and the detector only follows at 2 FPS.
            self.shared
                .counters
                .frames_dropped
                .fetch_add(1, Ordering::Relaxed);
            // A throttled frame proves the camera is alive, but it is not
            // evidence that a broken model recovered. The check and the
            // transition share one lock so a concurrent inference failure
            // cannot be overwritten by a frame that was already in flight.
            let changed = self.promote_connected_if_model_ready(generation, now);
            drop(detector_guard);
            if changed && self.is_current(generation) {
                self.publish_stream_checked(generation, StreamStatus::Connected);
            }
            return Ok(Vec::new());
        }

        // Count the attempt, not just the success. Otherwise a broken model
        // would retry on every incoming frame (30+ times per second) instead of
        // at the configured inference rate.
        {
            let mut state = lock(&self.shared.inner);
            if !self.is_current_locked(generation, &state) {
                return Err(EngineError::NotRunning);
            }
            state.last_inference_at = Some(Instant::now());
            state.last_inference_frame_at = state.last_frame_at;
        }

        let inference_started = Instant::now();
        let detections = match detector.detect(rgb_frame) {
            Ok(detections) => detections,
            Err(error) => {
                drop(detector_guard);
                observability::log_inference_failure();
                self.degrade_after_inference_failure(generation);
                return Err(error.into());
            }
        };
        let inference_elapsed = inference_started.elapsed();
        if !self.is_current(generation) {
            return Ok(Vec::new());
        }
        {
            let mut state = lock(&self.shared.inner);
            if self.is_current_locked(generation, &state) {
                record_inference_sample(&mut state.inference_samples, inference_elapsed);
            }
        }

        self.shared
            .counters
            .frames_sampled
            .fetch_add(1, Ordering::Relaxed);

        let pixel_boxes: Vec<Detection> = detections
            .iter()
            .map(|bbox| {
                Detection::new(
                    PixelBox::new(
                        f64::from(bbox.x),
                        f64::from(bbox.y),
                        f64::from(bbox.width),
                        f64::from(bbox.height),
                    ),
                    f64::from(bbox.confidence),
                )
            })
            .collect();

        let (stream_recovered, events) = {
            let mut state = lock(&self.shared.inner);
            if !self.is_current_locked(generation, &state) {
                return Ok(Vec::new());
            }
            // `RgbFrame::new` already validated the payload length, so the
            // signature always describes this frame. It is measured before the
            // tables so a camera that moved decides this frame, not the next.
            if let Ok(signature) = ViewSignature::from_rgb888(rgb, width, height) {
                state.observe_view(&signature, now);
            }
            // A successful inference is a real observation: mark the model
            // healthy and revive the spatial state machine before feeding it,
            // otherwise the tables would ignore this frame and stay `unknown`
            // forever. Both happen under one lock so a watchdog timeout cannot
            // land between the recovery and the observation.
            let stream_recovered = Self::mark_frame_healthy_locked(&self.shared, &mut state, now);
            let events = state.observe_frame(&pixel_boxes, frame, now);
            state.apply_events(&events);
            (stream_recovered, events)
        };

        drop(detector_guard);
        if self.is_current(generation) {
            self.publish_session_events(generation, stream_recovered, &events);
        }
        Ok(events)
    }

    /// Mark the detector healthy and revive the stream state machines.
    ///
    /// Idempotent: only the first caller after a failure publishes `connected`
    /// and increments the connect counter.
    #[cfg(test)]
    fn mark_frame_healthy(&self, now: Duration) -> bool {
        let changed = self.mark_frame_healthy_state(now);
        if changed {
            self.publish_stream(StreamStatus::Connected);
        }
        changed
    }

    /// Mutate stream/model state only; callers publish after dropping locks.
    #[cfg(test)]
    fn mark_frame_healthy_state(&self, now: Duration) -> bool {
        let mut state = lock(&self.shared.inner);
        Self::mark_frame_healthy_locked(&self.shared, &mut state, now)
    }

    /// Healthy transition with the state lock already held.
    fn mark_frame_healthy_locked(
        shared: &SharedState,
        state: &mut StateInner,
        now: Duration,
    ) -> bool {
        let model_recovered = !state.model_ready;
        state.model_ready = true;
        let changed = Self::promote_connected(shared, state, now);
        // A previous failure may have frozen the state machines while the
        // stream status was already `connected`. Revive them even when no
        // stream event needs publishing, or the next observation would be
        // ignored forever.
        if model_recovered && !changed {
            state.unfreeze_stream(now);
        }
        changed
    }

    /// Promote `connected` for a live frame only while the model is healthy.
    ///
    /// The generation check runs under the state lock together with the
    /// transition, so a frame from a closed session cannot revive the next
    /// camera's status.
    fn promote_connected_if_model_ready(&self, generation: u64, now: Duration) -> bool {
        let mut state = lock(&self.shared.inner);
        self.is_current_locked(generation, &state)
            && state.model_ready
            && Self::promote_connected(&self.shared, &mut state, now)
    }

    fn is_current(&self, generation: u64) -> bool {
        self.running.load(Ordering::Acquire)
            && self.generation.load(Ordering::Acquire) == generation
    }

    fn is_current_locked(&self, generation: u64, _state: &StateInner) -> bool {
        self.is_current(generation)
    }

    fn stream_is(&self, status: StreamStatus) -> bool {
        lock(&self.shared.inner).stream == status
    }

    /// Publish a stream event only if [generation] still owns the engine.
    fn publish_stream_checked(&self, generation: u64, status: StreamStatus) {
        let _emit = lock(&self.emit);
        if self.is_current(generation) {
            self.dispatch(&EngineEvent::Stream { status });
        }
    }

    /// Publish the stream recovery and table events of one analysed frame.
    fn publish_session_events(
        &self,
        generation: u64,
        stream_recovered: bool,
        events: &[TableEvent],
    ) {
        let _emit = lock(&self.emit);
        if !self.is_current(generation) {
            return;
        }
        if stream_recovered {
            self.dispatch(&EngineEvent::Stream {
                status: StreamStatus::Connected,
            });
        }
        for event in events {
            self.dispatch(&EngineEvent::Table {
                event: event.clone(),
            });
        }
    }

    /// Move the stream to `connected` and revive the spatial state machines.
    ///
    /// Returns `true` only when the status actually changed, so callers publish
    /// one event instead of one per frame.
    fn promote_connected(shared: &SharedState, state: &mut StateInner, now: Duration) -> bool {
        if state.stream == StreamStatus::Connected {
            return false;
        }
        state.stream = StreamStatus::Connected;
        state.unfreeze_stream(now);
        shared.counters.connects.fetch_add(1, Ordering::Relaxed);
        shared
            .counters
            .reconnect_failures
            .store(0, Ordering::Relaxed);
        true
    }

    /// Invalidate every occupancy reading after the model failed this frame.
    fn degrade_after_inference_failure(&self, generation: u64) {
        let outcome = {
            let mut state = lock(&self.shared.inner);
            if self.is_current(generation) {
                let report_status = state.stream != StreamStatus::Error;
                let now = state
                    .started_at
                    .map_or(Duration::ZERO, |started| started.elapsed());
                let events = state.mark_inference_failure(StreamStatus::Error, now);
                state.apply_events(&events);
                Some((events, report_status))
            } else {
                None
            }
        };
        let Some((events, report_status)) = outcome else {
            return;
        };
        let _emit = lock(&self.emit);
        if !self.is_current(generation) || !self.stream_is(StreamStatus::Error) {
            return;
        }
        if report_status {
            self.dispatch(&EngineEvent::Stream {
                status: StreamStatus::Error,
            });
        }
        for event in &events {
            self.dispatch(&EngineEvent::Table {
                event: event.clone(),
            });
        }
    }

    fn health_inner(&self) -> Result<EngineHealth, EngineError> {
        let state = lock(&self.shared.inner);
        let (available, occupied, unknown) = state.aggregate();
        let uptime = state
            .started_at
            .map_or(Duration::ZERO, |started| started.elapsed());

        Ok(EngineHealth {
            camera_id: state.camera_id.clone(),
            stream: state.stream,
            frames_in: self.shared.counters.frames_in.load(Ordering::Relaxed),
            frames_sampled: self.shared.counters.frames_sampled.load(Ordering::Relaxed),
            connects: self.shared.counters.connects.load(Ordering::Relaxed),
            reconnect_failures: self
                .shared
                .counters
                .reconnect_failures
                .load(Ordering::Relaxed),
            last_frame_age_ms: state.last_frame_at.map_or(0, |last| millis(last.elapsed())),
            tables: u32::try_from(state.tables.len()).unwrap_or(u32::MAX),
            tables_available: available,
            tables_occupied: occupied,
            tables_unknown: unknown,
            uptime_ms: millis(uptime),
            inference_fps: if state.started_at.is_none() {
                0.0
            } else {
                1.0 / state.inference_interval.as_secs_f64()
            },
            last_inference_age_ms: state
                .last_inference_at
                .map_or(0, |last| millis(last.elapsed())),
            frame_to_inference_ms: match (state.last_inference_at, state.last_inference_frame_at) {
                (Some(inferred), Some(frame)) if inferred >= frame => millis(inferred - frame),
                _ => 0,
            },
            rss_kb: resident_set_kb().unwrap_or(0),
            frames_dropped: self.shared.counters.frames_dropped.load(Ordering::Relaxed),
            inference_p50_ms: percentile_ms(&state.inference_samples, 50.0),
            inference_p95_ms: percentile_ms(&state.inference_samples, 95.0),
            needs_recalibration: state.needs_recalibration,
            view_moved: state.view.moved,
            view_changed_fraction: state.view.changed_fraction,
            model_ready: state.model_ready,
        })
    }

    fn session_time(&self) -> Duration {
        lock(&self.shared.inner)
            .started_at
            .map_or(Duration::ZERO, |started| started.elapsed())
    }

    fn debounce(&self) -> DebounceConfig {
        lock(&self.shared.inner)
            .spatial
            .as_ref()
            .map_or(DebounceConfig::default_hold(), |spatial| spatial.debounce())
    }

    fn publish_stream(&self, status: StreamStatus) {
        self.dispatch(&EngineEvent::Stream { status });
    }

    fn publish_tables(&self, events: &[TableEvent]) {
        for event in events {
            observability::log_table_event(
                &event.table_id,
                event.status.as_str(),
                event.persons_in_region,
            );
            self.dispatch(&EngineEvent::Table {
                event: event.clone(),
            });
        }
    }

    fn dispatch(&self, event: &EngineEvent) {
        let listeners: Vec<Arc<dyn EngineListener>> = lock(&self.listeners).clone();
        for listener in listeners {
            // A listener is caller code running across the FFI boundary. A
            // panic there must not poison the engine or skip later listeners.
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                listener.on_event(event.clone());
            }))
            .is_err()
            {
                observability::log_listener_panic();
            }
        }
    }
}

/// Frame-age threshold exposed to Kotlin for its own UI copy.
#[uniffi::export]
pub fn frame_stale_after_ms() -> u64 {
    millis(FRAME_STALE_AFTER)
}

fn validate_camera_id(value: &str) -> Result<(), EngineError> {
    let trimmed = value.trim();
    let valid = !trimmed.is_empty()
        && trimmed.len() <= MAX_CAMERA_ID_LEN
        && trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if !valid {
        return Err(EngineError::Config {
            reason: "camera id must be 1-64 characters of A-Z a-z 0-9 . _ -".to_string(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use spatial_engine::ViewVerdict;

    use super::*;

    const ONE_TABLE: &str = r#"{
        "version": 2,
        "video": { "width": 1280, "height": 720, "aspect_ratio": "16:9" },
        "tables": [
            { "id": "a", "polygon": [
                { "x": 0.1, "y": 0.1 },
                { "x": 0.3, "y": 0.1 },
                { "x": 0.3, "y": 0.3 }
            ] }
        ]
    }"#;

    struct PanickingListener;

    impl EngineListener for PanickingListener {
        fn on_event(&self, _event: EngineEvent) {
            panic!("listener exploded");
        }
    }

    #[derive(Default)]
    struct RecordingListener {
        events: Mutex<Vec<EngineEvent>>,
    }

    impl EngineListener for RecordingListener {
        fn on_event(&self, event: EngineEvent) {
            lock(&self.events).push(event);
        }
    }

    fn config(model_path: &str, tables_json: &str) -> EngineConfig {
        EngineConfig {
            camera_id: "camera-default".to_string(),
            model_path: model_path.to_string(),
            onnx_runtime_path: "no-such-onnxruntime.so".to_string(),
            tables_json: tables_json.to_string(),
            inference_fps: 2.0,
            debounce_ms: 1_000,
            intra_threads: 0,
            confidence_threshold: None,
            iou_threshold: None,
            min_box_px: None,
            input_size: None,
            anchor: None,
        }
    }

    #[test]
    fn omitted_thresholds_keep_the_detector_defaults() {
        // The FFI contract: `None` is "unchanged behaviour", so an app that
        // never sends a preset must not start detecting differently.
        let detector =
            resolve_detector_config(&config("model.onnx", ONE_TABLE)).expect("defaults are valid");

        assert_eq!(detector.confidence_threshold, ai_engine::DEFAULT_CONFIDENCE);
        assert_eq!(detector.iou_threshold, ai_engine::DEFAULT_IOU);
        assert_eq!(
            detector.filter.min_side_px,
            ai_engine::DEFAULT_MIN_SIDE_PX,
            "an omitted min_box_px keeps the published decoder floor"
        );
    }

    #[test]
    fn thresholds_and_filter_reach_the_detector_config() {
        let detector = resolve_detector_config(&EngineConfig {
            confidence_threshold: Some(0.45),
            iou_threshold: Some(0.6),
            min_box_px: Some(20),
            ..config("model.onnx", ONE_TABLE)
        })
        .expect("valid settings");

        assert_eq!(detector.confidence_threshold, 0.45);
        assert_eq!(detector.iou_threshold, 0.6);
        assert_eq!(
            detector.filter.min_side_px, 20.0,
            "min_box_px is measured on the source frame, not the model input"
        );
        assert_eq!(
            detector.filter,
            ai_engine::BoxFilter {
                min_side_px: 20.0,
                ..ai_engine::BoxFilter::default()
            },
            "only the floor changes; the aspect bounds stay at the Q-06 default"
        );
    }

    #[test]
    fn confidence_out_of_range_is_rejected_with_reason() {
        for value in [-0.1, 1.5, f32::NAN] {
            let error = resolve_detector_config(&EngineConfig {
                confidence_threshold: Some(value),
                ..config("model.onnx", ONE_TABLE)
            })
            .expect_err("an out-of-range confidence is a config error");
            let EngineError::Config { reason } = error else {
                panic!("a bad preset must be EngineError::Config, got {error:?}");
            };
            assert!(
                reason.contains("confidence_threshold"),
                "the reason must name the field so a preset can be fixed, got: {reason}"
            );
        }
    }

    #[test]
    fn iou_out_of_range_is_rejected_with_reason() {
        let error = resolve_detector_config(&EngineConfig {
            iou_threshold: Some(1.2),
            ..config("model.onnx", ONE_TABLE)
        })
        .expect_err("an out-of-range IoU is a config error");
        let EngineError::Config { reason } = error else {
            panic!("a bad preset must be EngineError::Config, got {error:?}");
        };
        assert!(
            reason.contains("iou_threshold"),
            "the reason must name the field, got: {reason}"
        );
    }

    #[test]
    fn min_box_px_out_of_range_is_rejected_with_reason() {
        let error = resolve_detector_config(&EngineConfig {
            min_box_px: Some(MAX_MIN_BOX_PX + 1),
            ..config("model.onnx", ONE_TABLE)
        })
        .expect_err("a floor above the decoder bound is a config error");
        let EngineError::Config { reason } = error else {
            panic!("a bad preset must be EngineError::Config, got {error:?}");
        };
        assert!(
            reason.contains("min_box_px"),
            "the reason must name the field, got: {reason}"
        );
    }

    #[test]
    fn an_omitted_input_size_keeps_the_detector_default() {
        let detector =
            resolve_detector_config(&config("model.onnx", ONE_TABLE)).expect("defaults are valid");
        assert_eq!(detector.input_size, ai_engine::DEFAULT_INPUT_SIZE);
    }

    #[test]
    fn a_requested_input_size_reaches_the_detector_config() {
        let detector = resolve_detector_config(&EngineConfig {
            input_size: Some(960),
            ..config("model.onnx", ONE_TABLE)
        })
        .expect("960 is a valid model input");
        assert_eq!(
            detector.input_size, 960,
            "Q-10: the caller must be able to raise the model input so a distant person keeps more pixels"
        );
    }

    #[test]
    fn input_size_out_of_range_is_rejected_with_reason() {
        for value in [0, 16, 1312, 2048] {
            let error = resolve_detector_config(&EngineConfig {
                input_size: Some(value),
                ..config("model.onnx", ONE_TABLE)
            })
            .expect_err("an out-of-range input size is a config error");
            let EngineError::Config { reason } = error else {
                panic!("a bad input size must be EngineError::Config, got {error:?}");
            };
            assert!(
                reason.contains("input_size"),
                "the reason must name the field, got: {reason}"
            );
        }
    }

    #[test]
    fn an_input_size_that_is_not_a_multiple_of_32_is_rejected() {
        let error = resolve_detector_config(&EngineConfig {
            input_size: Some(650),
            ..config("model.onnx", ONE_TABLE)
        })
        .expect_err("YOLO strides cannot produce a 650 input");
        let EngineError::Config { reason } = error else {
            panic!("a misaligned input size must be EngineError::Config, got {error:?}");
        };
        assert!(reason.contains("multiple of 32"), "got: {reason}");
    }

    #[test]
    fn a_requested_input_size_that_matches_the_model_is_accepted() {
        assert!(honoured_input_size(Some(960), 960).is_ok());
        assert!(
            honoured_input_size(None, 416).is_ok(),
            "an omitted input_size never conflicts with a static export"
        );
    }

    #[test]
    fn a_static_model_rejects_a_different_requested_input_size() {
        let error =
            honoured_input_size(Some(960), 640).expect_err("a static 640 export cannot run at 960");
        let EngineError::Config { reason } = error else {
            panic!("a static model must report EngineError::Config, got {error:?}");
        };
        assert!(
            reason.contains("960") && reason.contains("640"),
            "the reason must name both sizes, got: {reason}"
        );
    }

    #[test]
    fn the_ffi_floor_matches_the_decoder_bound() {
        // Two constants describe one limit; a drift would let the app send a
        // value the decoder cannot honour.
        assert_eq!(
            MAX_MIN_BOX_PX,
            ai_engine::postprocess::MAX_MIN_SIDE_PX as u32
        );
    }

    #[test]
    fn health_reports_a_camera_that_moved() {
        let engine = Engine::new();
        {
            let mut state = lock(&engine.shared.inner);
            state.view = ViewVerdict {
                moved: true,
                ..ViewVerdict::default()
            };
            state.needs_recalibration = true;
        }

        let health = engine.health().unwrap();
        assert!(health.view_moved);
        assert!(
            health.needs_recalibration,
            "the UI offers one recalibration path, so both flags must agree"
        );
    }

    #[test]
    fn an_explicit_thread_count_is_clamped_to_the_phone_cap() {
        assert_eq!(resolve_intra_threads(2), 2);
        assert_eq!(resolve_intra_threads(1), 1);
        assert_eq!(resolve_intra_threads(MAX_INTRA_THREADS + 10), 4);
    }

    #[test]
    fn zero_threads_keeps_the_phone_friendly_default() {
        let default = ai_engine::detector::default_intra_threads();
        assert_eq!(resolve_intra_threads(0), default);
        assert!((1..=4).contains(&default));
    }

    #[test]
    fn a_frame_with_the_wrong_payload_length_is_rejected_without_marking_the_camera_alive() {
        let engine = Engine::new();
        engine.running.store(true, Ordering::Release);

        // Width * height * 3 = 12 bytes, but only 11 are supplied.
        let error = engine
            .push_frame(2, 2, vec![0; 11])
            .expect_err("short payload must be rejected");

        assert!(matches!(error, EngineError::Frame { .. }));
        assert_eq!(
            engine.shared.counters.frames_in.load(Ordering::Relaxed),
            0,
            "a malformed frame is not evidence that the camera is alive"
        );
        assert_eq!(engine.health().unwrap().last_frame_age_ms, 0);
    }

    #[test]
    fn a_zero_sized_frame_is_rejected_without_panicking() {
        let engine = Engine::new();
        engine.running.store(true, Ordering::Release);

        let error = engine
            .push_frame(0, 0, Vec::new())
            .expect_err("zero dimensions must be rejected");

        assert!(matches!(error, EngineError::Frame { .. }));
    }

    #[test]
    fn dimensions_whose_byte_count_overflows_are_rejected_without_panicking() {
        let engine = Engine::new();
        engine.running.store(true, Ordering::Release);

        let error = engine
            .push_frame(u32::MAX, u32::MAX, Vec::new())
            .expect_err("overflowing dimensions must be rejected");

        assert!(matches!(error, EngineError::Frame { .. }));
    }

    #[test]
    fn a_valid_frame_without_a_detector_still_proves_the_camera_is_alive() {
        let engine = Engine::new();
        engine.running.store(true, Ordering::Release);

        // No model was loaded, so inference cannot run. The frame is still
        // accepted as liveness evidence before the detector check; that is what
        // keeps the watchdog honest when the model is missing.
        let error = engine
            .push_frame(1, 1, vec![0; 3])
            .expect_err("no detector means inference is unavailable");

        assert_eq!(error, EngineError::NotRunning);
        let health = engine.health().unwrap();
        assert_eq!(health.frames_in, 1);
        assert_eq!(health.frames_sampled, 0);
    }

    #[test]
    fn a_frame_that_is_slightly_early_is_still_due() {
        let interval = Duration::from_millis(500);
        // 45 ms early is inside the 50 ms slack for 2 FPS.
        assert!(due_after_slack(Duration::from_millis(455), interval));
        // 100 ms early is a real early frame and stays skipped.
        assert!(!due_after_slack(Duration::from_millis(400), interval));
        // After the full interval it is due without any slack.
        assert!(due_after_slack(Duration::from_millis(500), interval));
    }

    #[test]
    fn schedule_slack_never_exceeds_fifty_milliseconds() {
        let slow = Duration::from_secs(2);
        // 10% of 2 s would be 200 ms; the cap keeps it at 50 ms.
        assert!(due_after_slack(Duration::from_millis(1_950), slow));
        assert!(!due_after_slack(Duration::from_millis(1_900), slow));
    }

    #[test]
    fn a_frame_after_stop_is_rejected_and_does_not_advance_the_counters() {
        let engine = Engine::new();
        engine.running.store(true, Ordering::Release);
        engine.stop().expect("stop a running session");

        let error = engine
            .push_frame(1, 1, vec![0; 3])
            .expect_err("a stopped session must not accept frames");

        assert_eq!(error, EngineError::NotRunning);
        assert_eq!(engine.health().unwrap().frames_in, 0);
    }
    #[test]
    fn push_frame_before_start_is_rejected() {
        let engine = Engine::new();
        let error = engine.push_frame(1, 1, vec![0; 3]).unwrap_err();
        assert_eq!(error, EngineError::NotRunning);
    }

    #[test]
    fn stop_before_start_is_ok() {
        let engine = Engine::new();
        assert_eq!(engine.stop(), Ok(()));
    }

    #[test]
    fn invalid_tables_are_rejected() {
        let engine = Engine::new();
        let error = engine.set_tables("{not json".to_string()).unwrap_err();
        assert!(matches!(error, EngineError::Tables { .. }));
    }

    #[test]
    fn saving_a_map_on_a_connected_stream_keeps_it_connected() {
        let engine = Engine::new();
        let recorder = Arc::new(RecordingListener::default());
        engine.subscribe(Arc::clone(&recorder) as Arc<dyn EngineListener>);
        engine.running.store(true, Ordering::Release);
        {
            let mut state = lock(&engine.shared.inner);
            state
                .install_tables(
                    ONE_TABLE,
                    spatial_engine::DebounceConfig::default_hold(),
                    Duration::ZERO,
                )
                .unwrap();
            state.stream = StreamStatus::Connected;
        }
        lock(&recorder.events).clear();

        engine.set_tables(ONE_TABLE.to_string()).expect("valid map");

        let events = lock(&recorder.events);
        assert!(
            !events.iter().any(|event| matches!(
                event,
                EngineEvent::Stream {
                    status: StreamStatus::Connecting
                }
            )),
            "a polygon save must not flash a reconnect banner: {events:?}"
        );
        drop(events);
        assert_eq!(
            engine.health().unwrap().stream,
            StreamStatus::Connected,
            "the transport never went down"
        );
        assert_eq!(
            engine.health().unwrap().tables_unknown,
            1,
            "a new map stays unknown until a frame observes it"
        );
    }

    #[test]
    fn saving_a_map_before_the_stream_connects_still_announces_connecting() {
        let engine = Engine::new();
        let recorder = Arc::new(RecordingListener::default());
        engine.subscribe(Arc::clone(&recorder) as Arc<dyn EngineListener>);
        engine.running.store(true, Ordering::Release);

        engine.set_tables(ONE_TABLE.to_string()).expect("valid map");

        let events = lock(&recorder.events);
        assert_eq!(
            events.as_slice(),
            &[EngineEvent::Stream {
                status: StreamStatus::Connecting
            }]
        );
    }

    #[test]
    fn report_stream_error_requires_a_failure_status() {
        let engine = Engine::new();
        assert!(engine.report_stream_error(StreamStatus::Connected).is_err());
    }

    #[test]
    fn report_stream_error_before_start_is_rejected() {
        let engine = Engine::new();
        assert_eq!(
            engine.report_stream_error(StreamStatus::Timeout),
            Err(EngineError::NotRunning)
        );
    }

    #[test]
    fn a_panicking_listener_does_not_skip_later_listeners() {
        let engine = Engine::new();
        engine.subscribe(Arc::new(PanickingListener));
        let recorder = Arc::new(RecordingListener::default());
        engine.subscribe(Arc::clone(&recorder) as Arc<dyn EngineListener>);

        engine.publish_stream(StreamStatus::Connecting);

        let events = lock(&recorder.events);
        assert_eq!(
            events.as_slice(),
            &[EngineEvent::Stream {
                status: StreamStatus::Connecting
            }]
        );
    }

    #[test]
    fn engine_stays_usable_after_a_listener_panics() {
        let engine = Engine::new();
        engine.subscribe(Arc::new(PanickingListener));
        let recorder = Arc::new(RecordingListener::default());
        engine.subscribe(Arc::clone(&recorder) as Arc<dyn EngineListener>);

        engine.publish_stream(StreamStatus::Connecting);
        engine.publish_stream(StreamStatus::Connected);

        let events = lock(&recorder.events);
        assert_eq!(events.len(), 2);
        assert_eq!(
            events[1],
            EngineEvent::Stream {
                status: StreamStatus::Connected
            }
        );
        assert_eq!(engine.stop(), Ok(()));
    }

    #[test]
    fn unknown_anchor_name_is_a_config_error() {
        let engine = Engine::new();
        let error = engine
            .start(EngineConfig {
                anchor: Some("feet".to_string()),
                ..config("model.onnx", ONE_TABLE)
            })
            .unwrap_err();
        let EngineError::Config { reason } = error else {
            panic!("an unknown anchor must be EngineError::Config, got {error:?}");
        };
        assert!(
            reason.contains("anchor"),
            "the reason must name the field, got: {reason}"
        );
        assert_eq!(
            engine.push_frame(1, 1, vec![0; 3]).unwrap_err(),
            EngineError::NotRunning,
            "a rejected anchor must leave the engine stopped"
        );
    }

    #[test]
    fn a_known_anchor_name_is_accepted() {
        assert_eq!(resolve_anchor(None), Ok(Anchor::FootWithFallback));
        assert_eq!(resolve_anchor(Some("center")), Ok(Anchor::Center));
        assert_eq!(
            resolve_anchor(Some("bottom_center")),
            Ok(Anchor::BottomCenter)
        );
        assert_eq!(
            resolve_anchor(Some("foot_with_fallback")),
            Ok(Anchor::FootWithFallback)
        );
    }

    #[test]
    fn start_rejects_an_empty_model_path() {
        let engine = Engine::new();
        let error = engine.start(config("   ", ONE_TABLE)).unwrap_err();
        assert!(matches!(error, EngineError::Config { .. }));
        assert_eq!(
            engine.push_frame(1, 1, vec![0; 3]).unwrap_err(),
            EngineError::NotRunning
        );
    }

    #[test]
    fn start_rejects_a_camera_id_that_could_carry_a_credential() {
        let engine = Engine::new();
        for camera_id in [
            "",
            "   ",
            "rtsp://user:password@192.168.1.64/stream",
            "camera with space",
            "camera/one",
            "camera@one",
            "kamera-ü",
        ] {
            let mut candidate = config("model.onnx", ONE_TABLE);
            candidate.camera_id = camera_id.to_string();
            let error = engine.start(candidate).unwrap_err();
            assert!(
                matches!(error, EngineError::Config { .. }),
                "{camera_id:?} must be rejected"
            );
            assert!(!error.to_string().contains("password"));
        }
        assert_eq!(
            engine.push_frame(1, 1, vec![0; 3]).unwrap_err(),
            EngineError::NotRunning
        );
    }

    #[test]
    fn start_rejects_a_camera_id_longer_than_sixty_four_characters() {
        let engine = Engine::new();
        let mut candidate = config("model.onnx", ONE_TABLE);
        candidate.camera_id = "c".repeat(MAX_CAMERA_ID_LEN + 1);
        let error = engine.start(candidate).unwrap_err();
        assert!(matches!(error, EngineError::Config { .. }));
    }

    #[test]
    fn health_echoes_the_camera_id_of_the_active_session() {
        let engine = Engine::new();
        {
            let mut state = lock(&engine.shared.inner);
            state.camera_id = "cam-warung-depan".to_string();
        }
        assert_eq!(engine.health().unwrap().camera_id, "cam-warung-depan");
    }

    #[test]
    fn start_rejects_an_empty_table_set() {
        let tables = r#"{
            "version": 2,
            "video": { "width": 1280, "height": 720, "aspect_ratio": "16:9" },
            "tables": []
        }"#;
        let engine = Engine::new();
        let error = engine.start(config("model.onnx", tables)).unwrap_err();
        assert!(matches!(error, EngineError::Config { .. }));
    }

    #[test]
    fn start_rejects_a_missing_onnx_runtime_library() {
        let engine = Engine::new();
        let error = engine.start(config("model.onnx", ONE_TABLE)).unwrap_err();
        assert!(matches!(error, EngineError::Model { .. }));
        assert_eq!(
            engine.push_frame(1, 1, vec![0; 3]).unwrap_err(),
            EngineError::NotRunning
        );
    }

    #[test]
    fn every_frame_after_a_model_error_still_reports_unknown() {
        let engine = Engine::new();
        let recorder = Arc::new(RecordingListener::default());
        engine.subscribe(Arc::clone(&recorder) as Arc<dyn EngineListener>);
        engine.running.store(true, Ordering::Release);
        {
            let mut state = lock(&engine.shared.inner);
            state
                .install_tables(
                    ONE_TABLE,
                    spatial_engine::DebounceConfig::new(Duration::ZERO),
                    Duration::ZERO,
                )
                .unwrap();
            state.model_ready = true;
            state.stream = StreamStatus::Connected;
            state.unfreeze_stream(Duration::ZERO);
        }

        engine.degrade_after_inference_failure(engine.generation.load(Ordering::Acquire));
        engine.degrade_after_inference_failure(engine.generation.load(Ordering::Acquire));
        let health = engine.health().unwrap();

        assert_eq!(health.stream, StreamStatus::Error);
        assert!(!health.model_ready);
        assert_eq!(health.tables_unknown, 1);
        let events = lock(&recorder.events);
        let stream_errors = events
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    EngineEvent::Stream {
                        status: StreamStatus::Error
                    }
                )
            })
            .count();
        assert_eq!(stream_errors, 1, "repeated failures must not spam the UI");
    }

    #[test]
    fn a_healthy_frame_publishes_connected_once() {
        let engine = Engine::new();
        let recorder = Arc::new(RecordingListener::default());
        engine.subscribe(Arc::clone(&recorder) as Arc<dyn EngineListener>);
        {
            let mut state = lock(&engine.shared.inner);
            state
                .install_tables(
                    ONE_TABLE,
                    spatial_engine::DebounceConfig::new(Duration::ZERO),
                    Duration::ZERO,
                )
                .unwrap();
        }

        engine.mark_frame_healthy(Duration::ZERO);
        engine.mark_frame_healthy(Duration::from_millis(10));

        let events = lock(&recorder.events);
        assert_eq!(
            events.as_slice(),
            &[EngineEvent::Stream {
                status: StreamStatus::Connected
            }]
        );
    }

    #[test]
    fn inference_failure_marks_tables_unknown_and_recovery_publishes_connected() {
        let engine = Engine::new();
        let recorder = Arc::new(RecordingListener::default());
        engine.subscribe(Arc::clone(&recorder) as Arc<dyn EngineListener>);
        engine.running.store(true, Ordering::Release);
        {
            let mut state = lock(&engine.shared.inner);
            state
                .install_tables(
                    ONE_TABLE,
                    spatial_engine::DebounceConfig::new(Duration::ZERO),
                    Duration::ZERO,
                )
                .unwrap();
            state.model_ready = true;
            state.stream = StreamStatus::Connected;
            state.unfreeze_stream(Duration::ZERO);
        }

        engine.mark_frame_healthy(Duration::ZERO);
        engine.degrade_after_inference_failure(engine.generation.load(Ordering::Acquire));

        let health = engine.health().unwrap();
        assert_eq!(health.stream, StreamStatus::Error);
        assert!(!health.model_ready);
        assert_eq!(health.tables_unknown, 1);

        engine.mark_frame_healthy(Duration::from_millis(20));
        let health = engine.health().unwrap();
        assert_eq!(health.stream, StreamStatus::Connected);
        assert_eq!(health.tables_unknown, 1, "no observation happened yet");
        assert!(health.model_ready);
    }

    #[test]
    fn recovery_revives_the_spatial_state_machine_for_the_next_observation() {
        let engine = Engine::new();
        engine.running.store(true, Ordering::Release);
        {
            let mut state = lock(&engine.shared.inner);
            state
                .install_tables(
                    ONE_TABLE,
                    spatial_engine::DebounceConfig::new(Duration::ZERO),
                    Duration::ZERO,
                )
                .unwrap();
            state.model_ready = true;
            state.stream = StreamStatus::Connected;
            state.unfreeze_stream(Duration::ZERO);
        }
        engine.degrade_after_inference_failure(engine.generation.load(Ordering::Acquire));
        assert_eq!(engine.health().unwrap().tables_unknown, 1);

        engine.mark_frame_healthy(Duration::from_millis(20));
        let frame = FrameSize::new(1280, 720).unwrap();
        let events = {
            let mut state = lock(&engine.shared.inner);
            let events = state.observe_frame(&[], frame, Duration::from_millis(30));
            state.apply_events(&events);
            events
        };

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].status, crate::types::TableStatus::Available);
        assert_eq!(engine.health().unwrap().tables_available, 1);
    }

    #[test]
    fn a_throttled_frame_cannot_revive_a_model_that_just_failed() {
        let engine = Engine::new();
        {
            let mut state = lock(&engine.shared.inner);
            state
                .install_tables(
                    ONE_TABLE,
                    spatial_engine::DebounceConfig::new(Duration::ZERO),
                    Duration::ZERO,
                )
                .unwrap();
            state.model_ready = false;
            state.stream = StreamStatus::Error;
        }

        // The model is unhealthy, so a live-but-throttled frame must keep the
        // stream in `error` instead of flipping it back to `connected`.
        let generation = engine.generation.load(Ordering::Acquire);
        let changed =
            engine.promote_connected_if_model_ready(generation, Duration::from_millis(10));
        assert!(!changed);

        let health = engine.health().unwrap();
        assert_eq!(health.stream, StreamStatus::Error);
        assert!(!health.model_ready);
    }

    #[test]
    fn a_frame_that_finishes_after_stop_cannot_revive_connected() {
        let engine = Engine::new();
        {
            let mut state = lock(&engine.shared.inner);
            state
                .install_tables(
                    ONE_TABLE,
                    spatial_engine::DebounceConfig::new(Duration::ZERO),
                    Duration::ZERO,
                )
                .unwrap();
            state.model_ready = true;
            state.stream = StreamStatus::Error;
        }
        engine.running.store(false, Ordering::Release);

        let generation = engine.generation.load(Ordering::Acquire);
        let changed =
            engine.promote_connected_if_model_ready(generation, Duration::from_millis(10));

        assert!(!changed);
        assert_eq!(engine.health().unwrap().stream, StreamStatus::Error);
    }

    #[test]
    fn recovery_revives_tables_even_if_the_stream_never_left_connected() {
        let engine = Engine::new();
        {
            let mut state = lock(&engine.shared.inner);
            state
                .install_tables(
                    ONE_TABLE,
                    spatial_engine::DebounceConfig::new(Duration::ZERO),
                    Duration::ZERO,
                )
                .unwrap();
            state.model_ready = true;
            state.stream = StreamStatus::Connected;
            state.unfreeze_stream(Duration::ZERO);
        }
        {
            // Simulate a model failure that did not change the stream status.
            let mut state = lock(&engine.shared.inner);
            state.model_ready = false;
            let events = state.mark_stream_down(StreamStatus::Error, Duration::ZERO);
            state.apply_events(&events);
            state.stream = StreamStatus::Connected;
        }
        assert_eq!(engine.health().unwrap().tables_unknown, 1);

        engine.mark_frame_healthy(Duration::from_millis(20));

        let frame = FrameSize::new(1280, 720).unwrap();
        let events = {
            let mut state = lock(&engine.shared.inner);
            let events = state.observe_frame(&[], frame, Duration::from_millis(30));
            state.apply_events(&events);
            events
        };
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].status, crate::types::TableStatus::Available);
    }

    #[test]
    fn a_throttled_frame_from_the_previous_session_cannot_revive_the_new_one() {
        let engine = Engine::new();
        engine.running.store(true, Ordering::Release);
        {
            let mut state = lock(&engine.shared.inner);
            state
                .install_tables(
                    ONE_TABLE,
                    spatial_engine::DebounceConfig::new(Duration::ZERO),
                    Duration::ZERO,
                )
                .unwrap();
            state.model_ready = true;
            state.stream = StreamStatus::Error;
        }
        let stale_generation = engine.generation.load(Ordering::Acquire);
        engine.generation.fetch_add(1, Ordering::AcqRel);

        let changed =
            engine.promote_connected_if_model_ready(stale_generation, Duration::from_millis(10));

        assert!(!changed, "a frame from the old session must be ignored");
        assert_eq!(engine.health().unwrap().stream, StreamStatus::Error);
    }

    #[test]
    fn a_stale_inference_failure_cannot_poison_the_next_session() {
        let engine = Engine::new();
        engine.running.store(true, Ordering::Release);
        {
            let mut state = lock(&engine.shared.inner);
            state
                .install_tables(
                    ONE_TABLE,
                    spatial_engine::DebounceConfig::new(Duration::ZERO),
                    Duration::ZERO,
                )
                .unwrap();
            state.model_ready = true;
            state.stream = StreamStatus::Connected;
        }
        let stale_generation = engine.generation.load(Ordering::Acquire);
        engine.generation.fetch_add(1, Ordering::AcqRel);

        engine.degrade_after_inference_failure(stale_generation);

        let health = engine.health().unwrap();
        assert_eq!(health.stream, StreamStatus::Connected);
        assert!(health.model_ready);
    }

    #[test]
    fn a_stale_watchdog_timeout_is_not_published_after_recovery() {
        let engine = Engine::new();
        engine.running.store(true, Ordering::Release);
        let recorder = Arc::new(RecordingListener::default());
        engine.subscribe(Arc::clone(&recorder) as Arc<dyn EngineListener>);
        {
            let mut state = lock(&engine.shared.inner);
            state
                .install_tables(
                    ONE_TABLE,
                    spatial_engine::DebounceConfig::new(Duration::ZERO),
                    Duration::ZERO,
                )
                .unwrap();
            state.model_ready = true;
            state.stream = StreamStatus::Connected;
        }

        // A frame recovered the stream before the watchdog got to publish.
        engine.publish_stale(StreamStatus::Timeout, &[]);

        assert!(
            lock(&recorder.events).is_empty(),
            "a timeout must not overwrite a newer connected status"
        );
        assert_eq!(engine.health().unwrap().stream, StreamStatus::Connected);
    }

    #[test]
    fn a_current_watchdog_timeout_is_published() {
        let engine = Engine::new();
        engine.running.store(true, Ordering::Release);
        let recorder = Arc::new(RecordingListener::default());
        engine.subscribe(Arc::clone(&recorder) as Arc<dyn EngineListener>);
        {
            let mut state = lock(&engine.shared.inner);
            state.stream = StreamStatus::Timeout;
        }

        engine.publish_stale(StreamStatus::Timeout, &[]);

        let events = lock(&recorder.events);
        assert_eq!(events.len(), 1);
        assert!(matches!(
            events[0],
            EngineEvent::Stream {
                status: StreamStatus::Timeout
            }
        ));
    }

    #[test]
    fn the_benchmark_ceiling_is_24_not_10_fps() {
        assert_eq!(clamp_inference_fps(15.0), 15.0);
        assert_eq!(clamp_inference_fps(24.0), 24.0);
        assert_eq!(
            clamp_inference_fps(30.0),
            MAX_INFERENCE_FPS,
            "a request above the documented ceiling is capped, not rejected"
        );
    }

    #[test]
    fn non_finite_rates_fall_back_to_the_minimum() {
        assert_eq!(clamp_inference_fps(f64::NAN), MIN_INFERENCE_FPS);
        assert_eq!(clamp_inference_fps(f64::INFINITY), MIN_INFERENCE_FPS);
        assert_eq!(clamp_inference_fps(f64::NEG_INFINITY), MIN_INFERENCE_FPS);
        assert_eq!(clamp_inference_fps(0.0), MIN_INFERENCE_FPS);
    }

    #[test]
    fn a_failed_start_can_be_retried_instead_of_looking_running() {
        let engine = Engine::new();
        assert!(engine.start(config("model.onnx", ONE_TABLE)).is_err());
        let second = engine.start(config("model.onnx", ONE_TABLE)).unwrap_err();
        assert!(matches!(second, EngineError::Model { .. }));
    }

    #[test]
    fn health_reports_the_requested_rate_and_no_analysis_before_a_session() {
        let engine = Engine::new();
        let health = engine.health().unwrap();
        assert_eq!(health.inference_fps, 0.0);
        assert_eq!(health.last_inference_age_ms, 0);
        assert_eq!(health.frame_to_inference_ms, 0);
        assert!(!health.model_ready);
        assert_eq!(health.frames_dropped, 0);
        assert_eq!(health.inference_p50_ms, 0);
        assert_eq!(health.inference_p95_ms, 0);
    }

    #[test]
    fn changing_the_rate_before_a_session_is_rejected_and_changes_nothing() {
        let engine = Engine::new();

        let error = engine.set_inference_fps(12.0).unwrap_err();

        assert!(matches!(error, EngineError::NotRunning));
        assert_eq!(engine.health().unwrap().inference_fps, 0.0);
    }

    #[test]
    fn threshold_changes_are_rejected_before_a_session_starts() {
        let engine = Engine::new();

        let error = engine
            .set_detection_thresholds(0.45, 0.6)
            .expect_err("no detector is loaded before start");

        assert!(matches!(error, EngineError::NotRunning));
    }

    #[test]
    fn the_rate_setter_clamps_just_like_start() {
        let engine = Engine::new();
        engine.running.store(true, Ordering::Release);
        {
            let mut state = lock(&engine.shared.inner);
            state.begin_session(Instant::now());
        }

        engine.set_inference_fps(f64::NAN).unwrap();
        assert!((engine.health().unwrap().inference_fps - MIN_INFERENCE_FPS).abs() < 1e-6);
        engine.set_inference_fps(1_000.0).unwrap();
        assert!((engine.health().unwrap().inference_fps - MAX_INFERENCE_FPS).abs() < 1e-6);
    }

    #[test]
    fn a_rate_change_keeps_the_session_and_its_tables() {
        let engine = Engine::new();
        engine.running.store(true, Ordering::Release);
        {
            let mut state = lock(&engine.shared.inner);
            state.begin_session(Instant::now());
            state
                .install_tables(
                    ONE_TABLE,
                    DebounceConfig::new(Duration::ZERO),
                    Duration::ZERO,
                )
                .expect("fixture tables");
        }

        engine.set_inference_fps(1.0).unwrap();

        assert_eq!(engine.tables().unwrap().len(), 1);
        assert_eq!(engine.health().unwrap().tables, 1);
    }

    #[test]
    fn health_reports_the_latency_percentiles_of_the_recent_inference_window() {
        let engine = Engine::new();
        {
            let mut state = lock(&engine.shared.inner);
            for elapsed in [30_u64, 40, 50, 60, 70] {
                record_inference_sample(
                    &mut state.inference_samples,
                    Duration::from_millis(elapsed),
                );
            }
        }

        let health = engine.health().unwrap();
        assert_eq!(health.inference_p50_ms, 50);
        assert_eq!(health.inference_p95_ms, 70);
    }

    #[test]
    fn rss_is_reported_on_android_and_zero_only_when_the_platform_hides_it() {
        let engine = Engine::new();
        let health = engine.health().unwrap();
        // Host CI on Linux reads `/proc/self/status`; Windows has no `/proc`,
        // and `0` is the documented "not measured" value there.
        if cfg!(target_os = "linux") {
            assert!(health.rss_kb > 0, "RSS should be readable on Linux");
        }
    }

    #[test]
    fn health_reports_frame_to_inference_delay_after_an_inference_attempt() {
        let engine = Engine::new();
        let now = Instant::now();
        {
            let mut state = lock(&engine.shared.inner);
            state.last_frame_at = Some(now - Duration::from_millis(120));
            state.last_inference_frame_at = Some(now - Duration::from_millis(120));
            state.last_inference_at = Some(now - Duration::from_millis(20));
        }

        let health = engine.health().unwrap();
        assert!(
            (95..110).contains(&health.frame_to_inference_ms),
            "unexpected delay {}",
            health.frame_to_inference_ms
        );
    }

    #[test]
    fn queries_are_empty_before_a_session_starts() {
        let engine = Engine::new();
        assert!(engine.tables().unwrap().is_empty());
        assert!(engine.last_detections().unwrap().is_empty());
    }

    #[test]
    fn tables_returns_configured_labels_and_unknown_status() {
        let engine = Engine::new();
        engine
            .set_tables(
                r#"{
                    "version": 2,
                    "video": { "width": 1280, "height": 720, "aspect_ratio": "16:9" },
                    "tables": [
                        { "id": "meja-01", "label": "Meja Depan", "polygon": [
                            { "x": 0.1, "y": 0.1 }, { "x": 0.3, "y": 0.1 },
                            { "x": 0.3, "y": 0.3 }, { "x": 0.1, "y": 0.3 } ] }
                    ]
                }"#
                .to_string(),
            )
            .unwrap();

        let tables = engine.tables().unwrap();
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].table_id, "meja-01");
        assert_eq!(tables[0].label, "Meja Depan");
        assert_eq!(tables[0].status, crate::types::TableStatus::Unknown);
        assert_eq!(tables[0].persons_in_region, 0);
    }
}
