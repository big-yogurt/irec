use super::base::{CamPace, Camera, FrameSender, Stop};
use crate::{
    config::UsbConfig,
    data::{Frame, PixelFormat},
    error::{AppError, Result},
};
use std::{
    io,
    process::Stdio,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, BufReader},
    process::Command,
};

pub struct UsbCamera(pub UsbConfig);

pub fn usb_devices() -> Vec<String> {
    let mut nodes: Vec<_> = std::fs::read_dir("/dev")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path().to_str()?.to_owned();
            let index = path.strip_prefix("/dev/video")?.parse::<u16>().ok()?;
            (path == format!("/dev/video{index}")).then_some((index, path))
        })
        .collect();
    nodes.sort();
    nodes.into_iter().map(|(_, path)| path).collect()
}

impl Camera for UsbCamera {
    fn id(&self) -> &str {
        &self.0.id
    }
    fn run(&mut self, sender: FrameSender, stop: Stop, pace: Arc<CamPace>) -> Result<()> {
        if !self.0.valid() {
            return Err(AppError::Camera("invalid USB profile".into()));
        }
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| AppError::Camera(e.to_string()))?;
        rt.block_on(async {
            let shutdown = async {
                while !stop.is_stopped() {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            };
            let capture = async {
                loop {
                    match self.session(&sender, &pace).await {
                        Ok(()) => break,
                        Err(err) => tracing::warn!(camera = %self.id(), error = %err, "USB capture failed, retrying"),
                    }
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            };
            tokio::select! { _ = shutdown => (), _ = capture => () }
        });
        Ok(())
    }
}

impl UsbCamera {
    async fn session(&self, sender: &FrameSender, pace: &CamPace) -> io::Result<()> {
        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-nostdin", "-loglevel", "error", "-f", "v4l2"]);
        if let Some(size) = &self.0.size {
            cmd.args(["-video_size", size]);
        }
        if let Some(fps) = self.0.fps {
            cmd.arg("-framerate").arg(fps.to_string());
        }
        cmd.arg("-i").arg(&self.0.device);
        self.capture(cmd, sender, pace).await
    }

    async fn capture(
        &self,
        mut cmd: Command,
        sender: &FrameSender,
        pace: &CamPace,
    ) -> io::Result<()> {
        let mut child = cmd
            .args([
                "-an",
                "-pix_fmt",
                "gray",
                "-c:v",
                "pgm",
                "-f",
                "image2pipe",
                "pipe:1",
            ])
            .kill_on_drop(true)
            .stdout(Stdio::piped())
            .spawn()?;
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let mut last: Option<Instant> = None;
        loop {
            let frame =
                tokio::time::timeout(Duration::from_secs(5), read_frame(&mut reader, self.id()))
                    .await??;
            if last.is_none_or(|t| t.elapsed() >= pace.interval()) {
                if sender.send(frame).is_err() {
                    return Ok(());
                }
                last = Some(Instant::now());
            }
        }
    }
}

// FFmpeg emits a P5 header per frame, including the actual negotiated dimensions.
async fn read_frame(input: &mut (impl AsyncBufRead + Unpin), id: &str) -> io::Result<Frame> {
    let mut header = String::new();
    for _ in 0..3 {
        if input.read_line(&mut header).await? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
    }
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    let parts = header.split_whitespace().collect::<Vec<_>>();
    let ["P5", w, h, "255"] = parts.as_slice() else {
        return Err(invalid());
    };
    let width: u32 = w.parse().map_err(|_| invalid())?;
    let height: u32 = h.parse().map_err(|_| invalid())?;
    if !(1..=4096).contains(&width) || !(1..=4096).contains(&height) {
        return Err(invalid());
    }
    let mut data = vec![0; (width * height) as usize];
    input.read_exact(&mut data).await?;
    Ok(Frame {
        camera_id: id.into(),
        captured_at: SystemTime::now(),
        width,
        height,
        format: PixelFormat::Gray8,
        data,
    })
}

#[tokio::test]
async fn usb_reads_consecutive_frames_and_rejects_truncation() {
    let mut input = &b"P5\n2 1\n255\n\x00\xffP5\n1 1\n255\n\nP5\n2 2\n255\nx"[..];
    assert_eq!(read_frame(&mut input, "usb").await.unwrap().data, [0, 255]);
    assert_eq!(read_frame(&mut input, "usb").await.unwrap().data, [10]);
    assert!(read_frame(&mut input, "usb").await.is_err());
}

#[tokio::test]
#[ignore = "requires FFmpeg with lavfi"]
async fn usb_ffmpeg_delivers_gray_frame_to_camera_channel() {
    let camera = UsbCamera(UsbConfig {
        id: "test-video".into(),
        device: "/dev/video0".into(),
        size: None,
        fps: None,
        enabled: true,
    });
    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-nostdin",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "testsrc=size=320x240:rate=15",
        "-frames:v",
        "2",
    ]);
    let (sender, receiver) = FrameSender::channel();
    let result = camera.capture(cmd, &sender, &CamPace::new(0., 0., 0)).await;
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
    let slot = receiver.borrow();
    let stamped = slot.as_ref().unwrap();
    assert_eq!(stamped.sequence, 2);
    assert_eq!(stamped.frame.camera_id, "test-video");
    assert_eq!(stamped.frame.data.len(), 320 * 240);
    assert!(matches!(stamped.frame.format, PixelFormat::Gray8));
}
