//! Types that cross the UniFFI boundary.
//!
//! Durations are milliseconds (`u64`) instead of `std::time::Duration` so the
//! Kotlin binding is plain data with no hidden conversion. Timestamps are
//! monotonic milliseconds since the current engine start, not wall-clock time;
//! Kotlin maps them to `Instant`/`System.currentTimeMillis()` for display.

use spatial_engine::TableStatus as EngineTableStatus;

/// Stream connection state reported by [`crate::EngineHealth`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum StreamStatus {
    /// Not started, or stopped by the caller.
    Idle,
    /// Waiting for the first frame from the caller-owned source.
    Connecting,
    /// A frame arrived recently.
    Connected,
    /// The camera cannot be reached (wrong IP, different network, AP isolation).
    Unreachable,
    /// The TCP/RTSP handshake timed out, or frames stopped arriving.
    Timeout,
    /// The camera rejected the credentials.
    AuthFailed,
    /// The stream format is not supported.
    Protocol,
    /// The camera closed an established stream.
    Closed,
    /// Any other failure; details stay in native logs.
    Error,
}

impl StreamStatus {
    /// Stable lowercase form used by JSON and logs.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Connecting => "connecting",
            Self::Connected => "connected",
            Self::Unreachable => "unreachable",
            Self::Timeout => "timeout",
            Self::AuthFailed => "auth_failed",
            Self::Protocol => "protocol",
            Self::Closed => "closed",
            Self::Error => "error",
        }
    }
}

impl std::fmt::Display for StreamStatus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Table state. `Unknown` must never be folded into `Available`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TableStatus {
    /// No person is assigned to the table.
    Available,
    /// At least one person is assigned to the table.
    Occupied,
    /// The stream is down, stale, or the model is not ready.
    Unknown,
}

impl From<EngineTableStatus> for TableStatus {
    fn from(status: EngineTableStatus) -> Self {
        match status {
            EngineTableStatus::Available => Self::Available,
            EngineTableStatus::Occupied => Self::Occupied,
            EngineTableStatus::Unknown => Self::Unknown,
        }
    }
}

impl TableStatus {
    /// Stable lowercase form used by JSON and logs.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::Occupied => "occupied",
            Self::Unknown => "unknown",
        }
    }
}

/// One status transition for one table.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct TableEvent {
    /// Stable table identifier from the configuration.
    pub table_id: String,
    /// New status.
    pub status: TableStatus,
    /// Monotonic milliseconds since engine start when the transition became stable.
    pub since_ms: u64,
    /// Highest model confidence assigned to the table in that frame.
    pub confidence: f32,
    /// People assigned to the table in that frame.
    pub persons_in_region: u32,
}

/// Snapshot of one configured table plus its latest status.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct TableSnapshot {
    /// Stable table identifier from the configuration.
    pub table_id: String,
    /// Human readable label; falls back to the id when none was configured.
    pub label: String,
    /// Latest debounced status owned by Rust.
    pub status: TableStatus,
    /// People assigned to this table in the last analysed frame.
    pub persons_in_region: u32,
    /// Highest model confidence assigned to the table in that frame.
    pub confidence: f32,
    /// Monotonic milliseconds since engine start when the status became stable.
    pub since_ms: u64,
}

/// The part of the frame the user mapped for analysis, in normalised `0..=1`
/// coordinates.
///
/// Rust owns this because it is derived from the same polygons that decide the
/// table statuses: the overlay draws it as the blue "watched area" outline and
/// must never keep a second, hand-computed copy that can drift from the map the
/// counts come from. `None` (no region returned) means no table has been
/// mapped yet, which is not the same as a scope covering the whole frame.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct AnalysisRegion {
    /// Left edge as a fraction of the frame width.
    pub x: f32,
    /// Top edge as a fraction of the frame height.
    pub y: f32,
    /// Width as a fraction of the frame width.
    pub width: f32,
    /// Height as a fraction of the frame height.
    pub height: f32,
}

impl From<spatial_engine::AnalysisRegion> for AnalysisRegion {
    fn from(region: spatial_engine::AnalysisRegion) -> Self {
        Self {
            x: region.x as f32,
            y: region.y as f32,
            width: region.width as f32,
            height: region.height as f32,
        }
    }
}

/// One person box in normalised frame coordinates (`0.0..=1.0`).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DetectionBox {
    /// Left edge as a fraction of the frame width.
    pub x: f32,
    /// Top edge as a fraction of the frame height.
    pub y: f32,
    /// Box width as a fraction of the frame width.
    pub width: f32,
    /// Box height as a fraction of the frame height.
    pub height: f32,
    /// Model confidence for this person.
    pub confidence: f32,
    /// Sequence of the analysed frame these coordinates came from.
    ///
    /// Starts at `1` for the first analysed frame of a session and grows by one
    /// per analysis, so for the newest boxes it equals
    /// [`EngineHealth::frames_sampled`]. Two reads that return the same number
    /// saw one inference result: a box whose sequence did not move while the
    /// clock did is stale, not new.
    pub frame_seq: u64,
    /// Monotonic milliseconds since engine start when that frame arrived.
    ///
    /// Anchoring on the frame instead of the poll is what keeps a walking
    /// person's box on the person. Never wall-clock time, so a device clock
    /// change cannot make a fresh box look hours old. Paired with
    /// [`DetectionBox::age_ms`], which Rust derives from this stamp and the
    /// session clock at the moment the payload is served.
    pub captured_at_ms: u64,
    /// Age of the box in milliseconds at the moment this payload was read.
    ///
    /// Computed by Rust as `session_clock - captured_at_ms`, so the overlay
    /// never has to combine a box with an older health snapshot: the number is
    /// fresh even when the caller reuses a cached `EngineHealth`. Hide the
    /// overlay when this passes the staleness budget (Q-02 in
    /// `docs/detection-quality-todo.md`); never re-stamp it in Kotlin.
    pub age_ms: u64,
    /// Whether this box was kept from an earlier frame because the newest
    /// analysis did not contain it.
    ///
    /// A stale box is real - the person was there a frame or two ago - so the
    /// overlay should draw it dimmed rather than hide it: that is what stops
    /// the box from blinking when one detection is missed (Q-07 in
    /// `docs/detection-quality-todo.md`). [`DetectionBox::frame_seq`] and
    /// [`DetectionBox::age_ms`] still describe the frame the person was last
    /// seen in; `stale` is only the summary of that.
    pub stale: bool,
    /// Whether this person is inside the scope the user mapped for analysis.
    ///
    /// The scope is [`AnalysisRegion`], derived from the hand-drawn table
    /// polygons, so this flag is decided by the same geometry that decides the
    /// counts. Draw in-scope people as detected persons and leave out-of-scope
    /// boxes undrawn (or clearly secondary): a pedestrian walking past the
    /// warung is not a customer, and showing them as a hit makes the detector
    /// look wrong when it is only looking outside its assignment.
    ///
    /// Never re-derive this in Kotlin from the region: the centre test uses the
    /// normalised centroid of the box, exactly like
    /// `spatial_engine::multi_table` does for table assignment (Q-13).
    pub in_region: bool,
    /// True when the configured anchor had to fall back to the box centre
    /// because the person's feet are cut off by the bottom frame edge.
    ///
    /// Only `foot_with_fallback` can set this. The count for that person is
    /// then a guess, so the overlay may show it as less certain instead of
    /// pretending the feet were seen (Q-04).
    #[uniffi(default = false)]
    pub bbox_clipped: bool,
}

/// Event delivered to every subscribed listener, in order.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum EngineEvent {
    /// A table changed state.
    Table {
        /// The transition.
        event: TableEvent,
    },
    /// The stream health changed.
    Stream {
        /// New state.
        status: StreamStatus,
    },
}

/// Snapshot of engine health for diagnostics and the UI badge.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct EngineHealth {
    /// Stable camera identifier of the session that produced this snapshot.
    ///
    /// Empty before the first successful `start` and after a failed start. The
    /// engine serves one camera at a time, so this is the only camera whose
    /// counters and table statuses are reported here.
    pub camera_id: String,
    /// Current stream state.
    pub stream: StreamStatus,
    /// Frames accepted since start.
    pub frames_in: u64,
    /// Frames sampled for inference since start.
    ///
    /// The newest [`DetectionBox::frame_seq`] equals this counter, so a poll
    /// can tell "no analysis happened" from "analysis happened and found
    /// nobody" without comparing box coordinates.
    pub frames_sampled: u64,
    /// Successful stream connections since start.
    pub connects: u32,
    /// Failed connection attempts since the last success.
    pub reconnect_failures: u32,
    /// Age of the newest frame, or `0` before the first frame.
    pub last_frame_age_ms: u64,
    /// Configured tables.
    pub tables: u32,
    /// Tables currently `available`.
    pub tables_available: u32,
    /// Tables currently `occupied`.
    pub tables_occupied: u32,
    /// Tables currently `unknown`.
    pub tables_unknown: u32,
    /// Engine uptime since the current start.
    pub uptime_ms: u64,
    /// Inference rate the session requested, in frames per second.
    ///
    /// `0.0` before a session starts. The actual sampled rate can be lower
    /// when a frame takes longer than the interval; compare this with
    /// `frames_sampled`/`uptime_ms` to see the achievable rate.
    pub inference_fps: f64,
    /// Age of the last inference attempt, or `0` before the first one.
    pub last_inference_age_ms: u64,
    /// Delay from the newest frame arriving to the last inference attempt.
    ///
    /// `0` before any inference. This is the honest pipeline latency the UI
    /// shows beside the timestamp; a slow detector makes it grow while
    /// `last_frame_age_ms` alone only says how old the frame is.
    pub frame_to_inference_ms: u64,
    /// Resident set size of this process in KiB, read from `/proc/self/statm`.
    ///
    /// `0` when the platform does not expose it. This is the number a soak
    /// compares over time to tell a native leak from a Compose leak.
    pub rss_kb: u64,
    /// Frames that arrived while the detector was busy and were not sampled.
    ///
    /// A growing value at a fixed FPS means frames arrive faster than the
    /// detector can follow; it is drop-by-backpressure, never a queue.
    pub frames_dropped: u64,
    /// p50 of the recent inference window in milliseconds, or `0` before the
    /// first successful inference.
    pub inference_p50_ms: u64,
    /// p95 of the recent inference window in milliseconds, or `0` before the
    /// first successful inference.
    pub inference_p95_ms: u64,
    /// True when the live stream aspect ratio no longer matches the calibration.
    pub needs_recalibration: bool,
    /// True when the camera no longer looks at the scene the map was drawn for.
    ///
    /// A panned, tilted, or physically bumped camera keeps producing frames and
    /// plausible-looking detections, so nothing else in the engine notices. While
    /// this is true every table is reported `unknown`; asking the user to
    /// re-draw the map is the only honest fix.
    pub view_moved: bool,
    /// Fraction of the view grid that differs from the calibration frame,
    /// `0.0..=1.0`.
    ///
    /// `0.0` before the first compared frame. This is the number behind
    /// `view_moved`: a banner can say how far the view drifted instead of only
    /// that it changed, and a support report can tell "3% (lighting)" from
    /// "80% (camera knocked)".
    pub view_changed_fraction: f32,
    /// True when an ONNX model has been loaded.
    pub model_ready: bool,
}

/// Configuration for one engine start.
///
/// The engine does not open RTSP itself yet: the app decodes the preview and
/// supplies RGB frames through [`crate::Engine::push_frame`]. This keeps the
/// Rust side free of a hardware codec dependency while the status math and AI
/// inference stay authoritative in Rust.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct EngineConfig {
    /// Stable camera identifier this engine session belongs to.
    ///
    /// The FFI rejects blank values, values longer than 64 characters, and
    /// values containing anything other than `A-Z a-z 0-9 . _ -`. In particular
    /// a URL, `@`, `/`, or whitespace is rejected without echoing the input, so
    /// a credential cannot leak through the engine error.
    pub camera_id: String,
    /// Absolute path of the ONNX model (copied out of the APK cache first).
    pub model_path: String,
    /// Absolute path of `libonnxruntime.so`; required on Android.
    pub onnx_runtime_path: String,
    /// Table configuration JSON (`version: 2`, normalised coordinates).
    pub tables_json: String,
    /// Inference rate in frames per second; clamped to `0.5..=24`.
    pub inference_fps: f64,
    /// Debounce hold in milliseconds; clamped to `0..=60000`.
    pub debounce_ms: u64,
    /// ONNX Runtime intra-op threads for this session.
    ///
    /// `0` means "use the phone-friendly default"
    /// ([`ai_engine::detector::default_intra_threads`], capped at 4). A caller
    /// that wants to trade latency for CPU can pin a lower number; the value
    /// is clamped to `0..=4` so an exported config cannot oversubscribe a
    /// low-end phone.
    pub intra_threads: u32,
    /// Minimum person confidence for this session.
    ///
    /// `None` keeps the detector default (0.35). Values outside `0.0..=1.0` are
    /// rejected with an error that names the field; the engine never silently
    /// clamps, because a preset that cannot be honoured must not look like a
    /// working one. Raising it drops faint boxes (a chair mistaken for a
    /// person); lowering it keeps people sitting far from the camera but lets
    /// more furniture through. Q-05 in `docs/detection-quality-todo.md`.
    pub confidence_threshold: Option<f32>,
    /// NMS IoU threshold for this session.
    ///
    /// `None` keeps the detector default (0.5). Validated to `0.0..=1.0`.
    /// Lower values merge two people standing close into one box; higher
    /// values let a duplicate box survive next to the real one.
    pub iou_threshold: Option<f32>,
    /// Smallest accepted person-box side, in source-frame pixels.
    ///
    /// `None` keeps the decoder floor (12 px). Validated to `0..=512`; a floor
    /// larger than half the frame cannot remove "too small" boxes, it removes
    /// every box, so it is a configuration error rather than a setting.
    pub min_box_px: Option<u32>,
    /// Square model input side length, in pixels.
    ///
    /// `None` keeps the detector default (640). Validated to `32..=1280` and a
    /// multiple of 32, the same bounds the decoder enforces, so a caller cannot
    /// ask for a tensor the model cannot accept.
    ///
    /// Raising this is the only way to give a distant person more pixels before
    /// the model sees them: a 40 px person in a 640 capture stays 40 px in a
    /// 640 input, but becomes 60 px at 960. The cost is quadratic (~2.25x at
    /// 960), so it must not be raised without measuring latency on the device
    /// (`docs/detection-quality-todo.md` Q-10).
    ///
    /// A model that declares a static square input keeps its own size, so this
    /// field only changes a dynamic-axis export (the usual Ultralytics
    /// `dynamic=True`).
    ///
    /// The UniFFI default keeps the generated Kotlin constructor backward
    /// compatible: a call site written before this field existed keeps
    /// compiling and gets `None`, so adding the knob cannot break an app build.
    #[uniffi(default = None)]
    pub input_size: Option<u32>,
    /// Which point of a person box decides the table they occupy.
    ///
    /// `None` keeps the box centre, the behaviour every existing map was
    /// calibrated with. Accepted values are `center`, `bottom_center`, and
    /// `foot_with_fallback`; anything else is [`EngineError::Config`] naming
    /// this field rather than a silent fall back to the centre.
    ///
    /// This is a session setting, not part of `tables_json`, so a map keeps
    /// counting the same way until the caller opts into an experiment. Q-04 in
    /// `docs/detection-quality-todo.md` requires a three-anchor comparison on a
    /// real recording before the default may change.
    #[uniffi(default = None)]
    pub anchor: Option<String>,
}
