use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use futures::StreamExt;
use openh264::decoder::Decoder;
use openh264::formats::YUVSource;
use openh264::nal_units;
use retina::client::{self, PlayOptions, SessionOptions, SetupOptions};
use retina::codec::{CodecItem, FrameFormat};
use url::Url;

use crate::config::RtspConfig;
use crate::data::{Frame, PixelFormat};
use crate::error::{AppError, Result};

use super::base::{CamPace, Camera, FrameSender, Stop};

#[derive(Clone, Copy, PartialEq)]
enum Codec {
    H264,
    Jpeg,
}

pub struct RtspCamera {
    cfg: RtspConfig,
}

impl RtspCamera {
    pub fn new(cfg: RtspConfig) -> Self {
        Self { cfg }
    }
}

impl Camera for RtspCamera {
    fn id(&self) -> &str {
        &self.cfg.id
    }

    fn run(&mut self, sender: FrameSender, stop: Stop, pace: Arc<CamPace>) -> Result<()> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| AppError::Camera(format!("rtsp runtime: {e}")))?;

        let reconnect = Duration::from_millis(self.cfg.reconnect_delay_ms);
        while !stop.is_stopped() {
            if let Err(err) = rt.block_on(self.session(&sender, &stop, &pace)) {
                tracing::warn!(camera = %self.cfg.id, error = %err, "rtsp session ended, reconnecting");
            }
            if !stop.is_stopped() {
                sleep_stoppable(reconnect, &stop);
            }
        }
        Ok(())
    }
}

impl RtspCamera {
    // Одно подключение: DESCRIBE → SETUP → PLAY → декод кадров в Gray8
    async fn session(&self, sender: &FrameSender, stop: &Stop, pace: &Arc<CamPace>) -> Result<()> {
        let (url, credentials) = session_url(&self.cfg.url)?;

        let deadline = Duration::from_millis(self.cfg.read_timeout_ms);
        let mut session = tokio::time::timeout(
            deadline,
            client::Session::describe(url, SessionOptions::default().creds(credentials)),
        )
        .await
        .map_err(|_| AppError::Camera("RTSP DESCRIBE timeout".into()))?
        .map_err(|_| AppError::Camera("RTSP DESCRIBE failed".into()))?;

        let mut pick = None;
        for (i, s) in session.streams().iter().enumerate() {
            tracing::debug!(camera = %self.cfg.id, stream = i, media = s.media(), encoding = s.encoding_name(), "rtsp stream offered");
            if s.media() != "video" {
                continue;
            }
            match s.encoding_name().to_ascii_lowercase().as_str() {
                "h264" => pick = Some((i, Codec::H264)),
                "jpeg" if pick.is_none() => pick = Some((i, Codec::Jpeg)),
                _ => {}
            }
        }
        let (video, codec) =
            pick.ok_or_else(|| AppError::Camera("no supported video stream (h264/jpeg)".into()))?;

        let transport = match self.cfg.transport.as_str() {
            "auto" => client::Transport::default(),
            requested => requested
                .parse()
                .map_err(|_| AppError::Config("invalid RTSP transport".into()))?,
        };
        let setup = SetupOptions::default()
            .frame_format(FrameFormat::SIMPLE)
            .transport(transport);
        tokio::time::timeout(deadline, session.setup(video, setup))
            .await
            .map_err(|_| AppError::Camera("RTSP SETUP timeout".into()))?
            .map_err(|_| AppError::Camera("RTSP SETUP failed".into()))?;

        let playing = tokio::time::timeout(deadline, session.play(PlayOptions::default()))
            .await
            .map_err(|_| AppError::Camera("RTSP PLAY timeout".into()))?
            .map_err(|_| AppError::Camera("RTSP PLAY failed".into()))?;
        let mut demuxed = playing
            .demuxed()
            .map_err(|e| AppError::Camera(format!("rtsp demux: {e}")))?;

        let mut decoder = match codec {
            Codec::H264 => {
                Some(Decoder::new().map_err(|e| AppError::Camera(format!("h264 decoder: {e}")))?)
            }
            Codec::Jpeg => None,
        };
        tracing::info!(camera = %self.cfg.id, codec = codec_name(codec), "rtsp connected, decoding video");

        let mut last_sent = Instant::now()
            .checked_sub(Duration::from_secs(1))
            .unwrap_or_else(Instant::now);

        loop {
            if stop.is_stopped() {
                return Ok(());
            }

            let item = match tokio::time::timeout(deadline, demuxed.next())
                .await
                .map_err(|_| AppError::Camera("RTSP read timeout".into()))?
            {
                Some(Ok(item)) => item,
                Some(Err(_)) => return Err(AppError::Camera("RTSP stream failed".into())),
                None => return Ok(()),
            };

            let CodecItem::VideoFrame(frame) = item else {
                continue;
            };

            let decoded = match codec {
                Codec::H264 => decoder.as_mut().and_then(|d| decode_h264(d, frame.data())),
                Codec::Jpeg => decode_jpeg(frame.data()),
            };
            let Some((data, w, h)) = decoded else {
                continue;
            };

            if last_sent.elapsed()
                < pace
                    .interval()
                    .max(Duration::from_secs_f64(1.0 / self.cfg.fps))
            {
                continue;
            }
            last_sent = Instant::now();

            let out = Frame {
                camera_id: self.cfg.id.clone(),
                captured_at: SystemTime::now(),
                width: w,
                height: h,
                format: PixelFormat::Gray8,
                data,
            };

            if sender.send(out).is_err() {
                return Ok(());
            }
        }
    }
}

fn codec_name(codec: Codec) -> &'static str {
    match codec {
        Codec::H264 => "h264",
        Codec::Jpeg => "mjpeg",
    }
}

// Декодировать H.264 access unit (Annex B) и вернуть Y-плоскость как Gray8
fn decode_h264(decoder: &mut Decoder, au: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let mut latest: Option<(Vec<u8>, u32, u32)> = None;

    for nal in nal_units(au) {
        let Ok(Some(yuv)) = decoder.decode(nal) else {
            continue;
        };

        let (w, h) = yuv.dimensions();
        let (y_stride, _, _) = yuv.strides();
        let y = yuv.y();
        if y.len() < h.saturating_sub(1) * y_stride + w {
            continue;
        }

        let mut gray = vec![0u8; w * h];
        for row in 0..h {
            let src = row * y_stride;
            gray[row * w..row * w + w].copy_from_slice(&y[src..src + w]);
        }
        latest = Some((gray, w as u32, h as u32));
    }

    latest
}

// Декодировать один кадр MJPEG в Gray8 (берём последний SOI: retina иногда
// добавляет свой RFC2435-заголовок перед уже полным JFIF-кадром)
fn decode_jpeg(data: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let jpeg = &data[last_soi(data)..];
    let luma = image::load_from_memory(jpeg).ok()?.to_luma8();
    let (w, h) = (luma.width(), luma.height());
    Some((luma.into_raw(), w, h))
}

// Смещение последнего маркера SOI (FF D8)
fn last_soi(data: &[u8]) -> usize {
    let mut found = 0;
    let mut i = 0;
    while i + 1 < data.len() {
        if data[i] == 0xFF && data[i + 1] == 0xD8 {
            found = i;
        }
        i += 1;
    }
    found
}

fn sleep_stoppable(dur: Duration, stop: &Stop) {
    let step = Duration::from_millis(100);
    let mut left = dur;
    while left > Duration::ZERO && !stop.is_stopped() {
        let chunk = left.min(step);
        std::thread::sleep(chunk);
        left = left.saturating_sub(chunk);
    }
}

fn session_url(raw: &str) -> Result<(Url, Option<client::Credentials>)> {
    let invalid = || AppError::Camera("invalid RTSP credentials or URL".into());
    let mut url = Url::parse(raw).map_err(|_| invalid())?;
    if url.username().is_empty() && url.password().is_none() {
        return Ok((url, None));
    }
    let decode = |value: &str| {
        percent_encoding::percent_decode_str(value)
            .decode_utf8()
            .map(|text| text.into_owned())
            .map_err(|_| invalid())
    };
    let credentials = client::Credentials {
        username: decode(url.username())?,
        password: decode(url.password().unwrap_or_default())?,
    };
    url.set_password(None).map_err(|_| invalid())?;
    url.set_username("").map_err(|_| invalid())?;
    Ok((url, Some(credentials)))
}

#[test]
fn separates_credentials_from_rtsp_request_uri() {
    let (url, creds) = session_url("rtsp://a%40b:x%3Ay%2Bz@localhost:8554/live").unwrap();
    assert_eq!(url.as_str(), "rtsp://localhost:8554/live");
    let creds = creds.unwrap();
    assert_eq!(creds.username, "a@b");
    assert_eq!(creds.password, "x:y+z");
}
