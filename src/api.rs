use actix_multipart::Multipart;
use actix_web::http::StatusCode;
use actix_web::{web, HttpResponse, ResponseError};
use futures_util::StreamExt;
use serde::Serialize;
use thiserror::Error;

use crate::audio::{decode_audio_bytes, AudioError};
use crate::pitch::{analyze_audio, ProcessAudioResponse};

pub const MAX_UPLOAD_BYTES: usize = 10 * 1024 * 1024;

#[derive(Debug)]
struct UploadedAudio {
    bytes: Vec<u8>,
    filename: Option<String>,
}

#[derive(Debug, Error)]
pub enum ProcessingError {
    #[error(transparent)]
    Audio(#[from] AudioError),
}

#[derive(Debug, Error)]
pub enum ApiError {
    #[error("multipart payload error: {0}")]
    Multipart(#[from] actix_multipart::MultipartError),
    #[error("request must include an audio file in the multipart field named `file`")]
    MissingFile,
    #[error("uploaded audio exceeds the 10MB limit")]
    PayloadTooLarge,
    #[error(transparent)]
    Processing(#[from] ProcessingError),
    #[error("audio processing task failed: {0}")]
    Blocking(String),
}

#[derive(Debug, Serialize)]
struct ErrorResponse {
    error: String,
}

pub fn configure_routes(cfg: &mut web::ServiceConfig) {
    cfg.service(web::resource("/api/process-audio").route(web::post().to(process_audio)));
}

pub async fn process_audio(payload: Multipart) -> Result<HttpResponse, ApiError> {
    let upload = read_audio_upload(payload).await?;
    let UploadedAudio { bytes, filename } = upload;

    let response = web::block(move || process_uploaded_audio(bytes, filename.as_deref()))
        .await
        .map_err(|err| ApiError::Blocking(err.to_string()))??;

    Ok(HttpResponse::Ok().json(response))
}

pub fn process_uploaded_audio(
    bytes: Vec<u8>,
    filename: Option<&str>,
) -> Result<ProcessAudioResponse, ProcessingError> {
    let audio = decode_audio_bytes(bytes, filename)?;

    Ok(analyze_audio(&audio))
}

async fn read_audio_upload(mut payload: Multipart) -> Result<UploadedAudio, ApiError> {
    let mut fallback_upload = None;

    while let Some(field) = payload.next().await {
        let mut field = field?;
        let content_disposition = field.content_disposition().cloned();
        let field_name = content_disposition
            .as_ref()
            .and_then(|disposition| disposition.get_name())
            .unwrap_or_default();
        let filename = content_disposition
            .as_ref()
            .and_then(|disposition| disposition.get_filename())
            .map(str::to_string);

        let mut bytes = Vec::new();
        while let Some(chunk) = field.next().await {
            let chunk = chunk?;
            if bytes.len() + chunk.len() > MAX_UPLOAD_BYTES {
                return Err(ApiError::PayloadTooLarge);
            }
            bytes.extend_from_slice(&chunk);
        }

        if bytes.is_empty() {
            continue;
        }

        let upload = UploadedAudio { bytes, filename };
        if field_name == "file" {
            return Ok(upload);
        }

        fallback_upload.get_or_insert(upload);
    }

    fallback_upload.ok_or(ApiError::MissingFile)
}

impl ResponseError for ApiError {
    fn status_code(&self) -> StatusCode {
        match self {
            Self::Multipart(_)
            | Self::MissingFile
            | Self::Processing(ProcessingError::Audio(_)) => StatusCode::BAD_REQUEST,
            Self::PayloadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::Blocking(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn error_response(&self) -> HttpResponse {
        HttpResponse::build(self.status_code()).json(ErrorResponse {
            error: self.to_string(),
        })
    }
}
