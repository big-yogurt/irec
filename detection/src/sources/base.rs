use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use tokio::sync::watch;

use crate::data::Frame;
use crate::error::Result;

pub struct StampedFrame {
    pub sequence: u64,
    pub queued_at: Instant,
    pub frame: Arc<Frame>,
}

impl Clone for StampedFrame {
    fn clone(&self) -> Self {
        Self {
            sequence: self.sequence,
            queued_at: self.queued_at,
            frame: self.frame.clone(),
        }
    }
}

pub struct FrameSender {
    sender: watch::Sender<Option<StampedFrame>>,
    sequence: AtomicU64,
}

pub type FrameReceiver = watch::Receiver<Option<StampedFrame>>;

impl FrameSender {
    pub(crate) fn channel() -> (Self, FrameReceiver) {
        let (sender, receiver) = watch::channel(None);
        (
            Self {
                sender,
                sequence: AtomicU64::new(0),
            },
            receiver,
        )
    }

    pub fn send(&self, frame: Frame) -> Result<()> {
        self.sender
            .send(Some(StampedFrame {
                queued_at: Instant::now(),
                sequence: self.sequence.fetch_add(1, Ordering::Relaxed) + 1,
                frame: Arc::new(frame),
            }))
            .map_err(|_| crate::error::AppError::Camera("frame receiver closed".into()))
    }
}

pub struct CamPace {
    start: Instant,
    hot_until_ms: AtomicU64,
    cold_ns: AtomicU64,
    hot_ns: AtomicU64,
    hold: Duration,
}

impl CamPace {
    pub fn new(cold_fps: f64, hot_fps: f64, hot_hold_ms: u64) -> Arc<Self> {
        Arc::new(Self {
            start: Instant::now(),
            hot_until_ms: AtomicU64::new(0),
            cold_ns: AtomicU64::new(ns_of(cold_fps)),
            hot_ns: AtomicU64::new(ns_of(hot_fps)),
            hold: Duration::from_millis(hot_hold_ms),
        })
    }

    pub fn set_fps(&self, fps: f64) {
        let ns = ns_of(fps);
        self.cold_ns.store(ns, Ordering::Relaxed);
        self.hot_ns.store(ns, Ordering::Relaxed);
    }

    fn now_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    // Код замечен — держим камеру горячей ещё hold миллисекунд
    pub fn mark_seen(&self) {
        let until = self.now_ms() + self.hold.as_millis() as u64;
        self.hot_until_ms.store(until, Ordering::Relaxed);
    }

    pub fn is_hot(&self) -> bool {
        self.now_ms() < self.hot_until_ms.load(Ordering::Relaxed)
    }

    // Минимальный интервал между кадрами при текущем режиме
    pub fn interval(&self) -> Duration {
        let ns = if self.is_hot() {
            self.hot_ns.load(Ordering::Relaxed)
        } else {
            self.cold_ns.load(Ordering::Relaxed)
        };
        Duration::from_nanos(ns)
    }
}

fn ns_of(fps: f64) -> u64 {
    if fps > 0.0 {
        (1_000_000_000.0 / fps) as u64
    } else {
        0
    }
}

#[derive(Clone, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    pub fn inner(&self) -> Arc<AtomicBool> {
        self.0.clone()
    }
}

pub trait Camera: Send {
    fn id(&self) -> &str;
    fn run(&mut self, sender: FrameSender, stop: Stop, pace: Arc<CamPace>) -> Result<()>;
}
