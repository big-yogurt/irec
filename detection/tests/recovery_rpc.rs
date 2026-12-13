use std::io::Cursor;
use std::time::{Duration, SystemTime};

use axum::Router;
use image::{GrayImage, ImageFormat};
use rdm_vision::config::{RecognitionConfig, RestoreConfig};
use rdm_vision::data::{Frame, PixelFormat};
use rdm_vision::decoder::Reader;
use rdm_vision::geometry::Cropper;
use rdm_vision::recovery_client::proto::irec_server::{Irec, IrecServer};
use rdm_vision::recovery_client::proto::{RecoveryRequest, RecoveryResponse};
use rdm_vision::recovery_client::{RestoreClient, RestoreFailure};
use tokio::net::TcpListener;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tonic::{Request, Response, Status};

const WAIT_MS: u64 = 400;
const EVENT: i64 = 42;
const CONTROL_CODE: &str = "DM-RECOVERY-0042";

#[derive(Clone, Default)]
struct RecoveryFixture {
    slow_request: std::sync::Arc<Notify>,
}

#[tonic::async_trait]
impl Irec for RecoveryFixture {
    async fn recovery_image(
        &self,
        request: Request<RecoveryRequest>,
    ) -> Result<Response<RecoveryResponse>, Status> {
        let has_deadline = request.metadata().contains_key("grpc-timeout");
        let request = request.into_inner();
        assert_eq!(request.event_id, EVENT);
        assert_eq!(request.timeout_ms, WAIT_MS);
        assert_eq!(request.mime_type, "image/png");
        let input = image::load_from_memory_with_format(&request.image, ImageFormat::Png)
            .unwrap()
            .into_luma8();
        assert_eq!(input.into_raw(), vec![12, 200, 30, 40]);

        let mut response = RecoveryResponse {
            image: png(2, 2),
            mime_type: "image/png".into(),
            request_id: request.request_id.clone(),
            diagnostics: None,
        };
        match request.request_id.as_str() {
            "foreign" => response.request_id = "another-request".into(),
            "legacy" => response.request_id.clear(),
            "wrong-mime" => response.mime_type = "image/jpeg".into(),
            "truncated" => {
                response.image.pop();
            }
            "bad-crc" => *response.image.last_mut().unwrap() ^= 1,
            "wide" => response.image = png(2049, 1),
            "oversize" => response.image = vec![0; 4 * 1024 * 1024],
            "readable" => response.image = symbol_png(),
            "unavailable" => return Err(Status::unavailable("fixture unavailable")),
            "late" => {
                self.slow_request.notify_one();
                tokio::time::sleep(Duration::from_millis(WAIT_MS * 3)).await;
            }
            "deadline-metadata" if !has_deadline => {
                return Err(Status::invalid_argument("missing grpc-timeout"));
            }
            _ => {}
        }
        Ok(Response::new(response))
    }
}

fn png(width: u32, height: u32) -> Vec<u8> {
    encode_png(GrayImage::from_pixel(width, height, image::Luma([91])))
}

fn symbol_png() -> Vec<u8> {
    use rxing::{BarcodeFormat, Writer, datamatrix::DataMatrixWriter};

    let matrix = DataMatrixWriter
        .encode(CONTROL_CODE, &BarcodeFormat::DATA_MATRIX, 112, 112)
        .unwrap();
    let image = GrayImage::from_fn(matrix.getWidth(), matrix.getHeight(), |x, y| {
        image::Luma([if matrix.get(x, y) { 0 } else { 255 }])
    });
    encode_png(image)
}

fn encode_png(image: GrayImage) -> Vec<u8> {
    let mut buffer = Cursor::new(Vec::new());
    image.write_to(&mut buffer, ImageFormat::Png).unwrap();
    buffer.into_inner()
}

async fn serve() -> (RestoreClient, RecoveryFixture, JoinHandle<()>) {
    let fixture = RecoveryFixture::default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new().fallback_service(IrecServer::new(fixture.clone()));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = RestoreClient::new(&RestoreConfig {
        endpoint: format!("http://{address}"),
        timeout_ms: WAIT_MS,
        ..Default::default()
    })
    .unwrap();
    (client, fixture, server)
}

fn frame() -> Frame {
    Frame {
        camera_id: "fixture-camera".into(),
        captured_at: SystemTime::UNIX_EPOCH + Duration::from_secs(17),
        width: 2,
        height: 2,
        format: PixelFormat::Gray8,
        data: vec![12, 200, 30, 40],
    }
}

#[tokio::test]
async fn rejects_incomplete_and_incompatible_replies() {
    let (client, _, server) = serve().await;
    for id in [
        "foreign",
        "legacy",
        "wrong-mime",
        "truncated",
        "bad-crc",
        "wide",
        "oversize",
    ] {
        assert_eq!(
            client.fix(&frame(), id, EVENT).await.unwrap_err(),
            RestoreFailure::InvalidResponse,
            "{id}"
        );
    }
    server.abort();
}

#[tokio::test]
async fn sends_deadline_and_preserves_frame_identity() {
    let (client, _, server) = serve().await;
    let input = frame();
    let (restored, diagnostics) = client
        .fix(&input, "deadline-metadata", EVENT)
        .await
        .unwrap();
    assert!(diagnostics.is_none());
    assert_eq!(restored.camera_id, input.camera_id);
    assert_eq!(restored.captured_at, input.captured_at);
    assert_eq!((restored.width, restored.height), (2, 2));
    assert_eq!(restored.data, vec![91; 4]);
    server.abort();
}

#[tokio::test]
async fn reads_the_control_symbol_after_recovery() {
    let (client, _, server) = serve().await;
    let reader = Reader::new(&RecognitionConfig::default(), 100);
    let input = frame();
    assert!(reader.read_roi(&input).text.is_none());

    let (restored, _) = client.fix(&input, "readable", EVENT).await.unwrap();
    let framed = Cropper::new().quiet_zone(&restored);
    assert_eq!(reader.read_roi(&framed).text.as_deref(), Some(CONTROL_CODE));
    server.abort();
}

#[tokio::test]
async fn a_delayed_call_expires_while_another_call_can_complete() {
    let (client, fixture, server) = serve().await;
    let other = client.clone();
    let delayed = tokio::spawn(async move { other.fix(&frame(), "late", EVENT).await });
    tokio::time::timeout(Duration::from_secs(2), fixture.slow_request.notified())
        .await
        .unwrap();
    assert!(client.fix(&frame(), "parallel", EVENT).await.is_ok());
    assert_eq!(
        delayed.await.unwrap().unwrap_err(),
        RestoreFailure::Deadline
    );
    assert_eq!(
        client
            .fix(&frame(), "unavailable", EVENT)
            .await
            .unwrap_err(),
        RestoreFailure::Unavailable
    );
    assert!(client.fix(&frame(), "next", EVENT).await.is_ok());
    server.abort();
}
