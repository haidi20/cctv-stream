//! Live camera soak harness (R-P1-3 in `docs/mvp-priority.md`).
//!
//! Host-only and opt-in. Nothing here runs in `cargo test --workspace` unless a
//! camera is explicitly handed over, so CI stays hermetic and no address or
//! credential is committed:
//!
//! - `RTSP_URL` - full EZVIZ (or any H.264 RTSP) URL, credentials included when
//!   the camera needs them. Unset or blank prints a skip line and returns.
//! - `CCTV_RTSP_UNITS` - access units to read per connection (default 25,
//!   clamped to `1..=10_000`).
//!
//! What it proves that the loopback mock cannot:
//!
//! 1. the handshake and PLAY work against a real camera, not only a scripted
//!    loopback server;
//! 2. at least one keyframe arrives, so a decoder could start;
//! 3. NPT advances, so the units are a stream and not the same packet repeated;
//! 4. dropping the session and reconnecting works, which is the recovery path
//!    the watchdog relies on;
//! 5. the redacted endpoint never carries the password, even on the live URL.
//!
//! The URL is never printed. On failure the message names the error kind, not
//! the endpoint.

#![cfg(feature = "rtsp")]

mod support;

use std::time::Duration;

use stream_engine::{redact_endpoint, ReconnectPolicy, RtspConfig, RtspSource, StreamErrorKind};

/// Generous read budget: a real camera may need a moment after PLAY, and a
/// slow Wi-Fi link should surface as a slow pass rather than a flaky failure.
const READ_TIMEOUT: Duration = Duration::from_secs(15);
/// Connect + DESCRIBE budget for a camera on the local network.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Reconnect attempts before the harness gives up.
const RECONNECT_ATTEMPTS: usize = 3;
const DEFAULT_UNITS: usize = 25;
const MAX_UNITS: usize = 10_000;

fn live_url() -> Option<String> {
    std::env::var("RTSP_URL")
        .ok()
        .map(|url| url.trim().to_string())
        .filter(|url| !url.is_empty())
}

fn unit_budget() -> usize {
    std::env::var("CCTV_RTSP_UNITS")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .map_or(DEFAULT_UNITS, |value| value.clamp(1, MAX_UNITS))
}

fn config(url: &str) -> RtspConfig {
    let mut config = RtspConfig::new(url.to_string());
    config.connect_timeout = CONNECT_TIMEOUT;
    config
}

/// Read `units` access units, returning how many arrived and whether a
/// keyframe was among them.
///
/// `npt` must strictly increase: a camera replaying one timestamp would pass a
/// count-only check while delivering nothing new to the decoder.
fn read_units(source: &mut RtspSource, units: usize) -> Result<(usize, bool), String> {
    let mut seen = 0_usize;
    let mut keyframe = false;
    let mut last_npt = None;

    while seen < units {
        let unit = source
            .next_unit(READ_TIMEOUT)
            .map_err(|error| format!("read failed with kind {}", error.kind().as_str()))?
            .ok_or_else(|| "camera ended the presentation before the budget".to_string())?;

        keyframe |= unit.keyframe;
        if let Some(previous) = last_npt {
            if unit.npt <= previous {
                return Err(format!(
                    "NPT did not advance: {previous:?} then {:?}",
                    unit.npt
                ));
            }
        }
        last_npt = Some(unit.npt);
        seen += 1;
    }

    Ok((seen, keyframe))
}

#[test]
fn a_real_camera_streams_and_reconnects_without_leaking_credentials() {
    let Some(url) = live_url() else {
        eprintln!("skipped: set RTSP_URL to run the live camera harness");
        return;
    };
    let units = unit_budget();

    // The redaction check runs before any network call so a bad log line is
    // caught even when the camera is offline.
    let described = redact_endpoint(&url);
    assert_eq!(
        config(&url).describe(),
        described,
        "RtspConfig must describe the endpoint the same way the log helper does"
    );
    assert!(!described.contains('@'), "userinfo leaked: {described}");
    if let Some(password) = password_of(&url) {
        assert!(
            !described.contains(&password),
            "the redacted endpoint must not carry the password"
        );
    }

    let mut source = RtspSource::connect(config(&url)).unwrap_or_else(|error| {
        panic!(
            "live connect failed with kind {}; check RTSP_URL and the camera",
            error.kind().as_str()
        )
    });
    assert_eq!(
        source.describe(),
        described,
        "describe() must stay redacted"
    );

    let (first_batch, first_keyframe) =
        read_units(&mut source, units).expect("the live camera must deliver the first batch");
    assert_eq!(first_batch, units);
    assert!(
        first_keyframe,
        "no IDR in {units} units: a decoder could never start"
    );
    println!("live: read {first_batch} units from {described} (keyframe seen), reconnecting");

    // Dropping runs TEARDOWN and releases the socket, which is exactly the
    // path a camera reboot or Wi-Fi blip takes through the engine.
    drop(source);

    let mut policy = ReconnectPolicy::default_policy();
    let mut reconnected = None;
    let mut last_kind = None;
    for attempt in 0..RECONNECT_ATTEMPTS {
        match RtspSource::connect(config(&url)) {
            Ok(source) => {
                reconnected = Some(source);
                policy.reset();
                println!("live: reconnected on attempt {}", attempt + 1);
                break;
            }
            Err(error) => {
                last_kind = Some(error.kind());
                let delay = policy.next_delay();
                std::thread::sleep(delay);
            }
        }
    }

    let mut source = reconnected.unwrap_or_else(|| {
        panic!(
            "reconnect failed after {RECONNECT_ATTEMPTS} attempts; last kind {:?}",
            last_kind.map(StreamErrorKind::as_str)
        )
    });

    let (second_batch, _) =
        read_units(&mut source, units).expect("the reconnected session must deliver media");
    assert_eq!(
        second_batch, units,
        "the session after reconnect delivered fewer units than requested"
    );
    println!("live: read {second_batch} units after reconnect; soak harness passed");
}

/// Proves the read loop itself works without a camera: the same code path the
/// live test uses, driven by the loopback mock instead.
#[test]
fn the_read_loop_accepts_a_loopback_camera() {
    let camera = support::MockRtsp::streaming();
    let mut source =
        RtspSource::connect(config(&camera.url())).expect("loopback camera accepts the session");

    let (units, keyframe) = read_units(&mut source, 2).expect("the mock streams two units");
    assert_eq!(units, 2);
    assert!(keyframe, "the mock starts with an IDR");
}

/// Password from `scheme://user:password@host`, or `None` when the URL has no
/// userinfo. Only used to assert that redaction dropped it.
fn password_of(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("://")?;
    let (userinfo, _) = rest.split_once('@')?;
    let (_, password) = userinfo.split_once(':')?;
    (!password.is_empty()).then(|| password.to_string())
}

#[test]
fn password_extraction_only_looks_at_userinfo() {
    assert_eq!(
        password_of("rtsp://admin:hunter2@10.0.0.2:554/stream1"),
        Some("hunter2".to_string())
    );
    assert_eq!(password_of("rtsp://10.0.0.2:554/stream1"), None);
    assert_eq!(password_of("rtsp://admin@10.0.0.2/live"), None);
    assert_eq!(password_of("not-a-url"), None);
}
