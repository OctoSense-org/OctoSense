//! Speech-to-text (ASR) transcription via the user's configured OpenAI route
//! (`POST /v1/audio/transcriptions` with `gpt-transcribe`).
//!
//! Credentials stay strictly host-owned inside `ModelHost`; no API key or raw
//! provider error body ever leaves this module.
use super::{Candidate, Code, Refusal};
use crate::probe;
use serde_json::Value;
use std::io::Read;
use std::time::Duration;
use url::Url;

/// Maximum WAV upload size (2 MiB ≈ 65 s of 16 kHz mono PCM16 WAV).
pub const MAX_AUDIO_BYTES: usize = 2 * 1024 * 1024;
/// Maximum response size read from the transcription endpoint.
const MAX_RESPONSE_BYTES: usize = 256 * 1024;
/// Maximum prompt hint length (UTF-8 bytes).
const MAX_PROMPT_BYTES: usize = 2_000;
/// Recommended OpenAI file transcription model.
pub const PRIMARY_MODEL: &str = "gpt-transcribe";
/// Fallback for older OpenAI-compatible gateways that have not enabled
/// `gpt-transcribe` yet (used only on explicit model-not-found HTTP 400/404).
pub const FALLBACK_MODEL: &str = "gpt-4o-mini-transcribe";

pub(crate) struct Route {
    pub url: String,
    pub key: String,
}

pub(crate) trait BinaryTransport: Send + Sync {
    fn post_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<(u16, Vec<u8>), String>;
}

pub(crate) struct HttpBinary;

impl BinaryTransport for HttpBinary {
    fn post_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<(u16, Vec<u8>), String> {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(60))
            .redirects(0)
            .build();
        let mut request = agent.post(url);
        for (name, value) in headers {
            request = request.set(name, value);
        }
        let response = match request.send_bytes(body) {
            Ok(r) => r,
            Err(ureq::Error::Status(_, r)) => r,
            Err(_) => {
                return Err(
                    "Could not reach the speech transcription service. Check your network."
                        .into(),
                );
            }
        };
        let status = response.status();
        let mut bytes = Vec::new();
        response
            .into_reader()
            .take(MAX_RESPONSE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "The speech transcription response was interrupted.".to_string())?;
        if bytes.len() > MAX_RESPONSE_BYTES {
            return Err("The speech transcription response exceeded the host limit.".into());
        }
        Ok((status, bytes))
    }
}

pub(crate) fn select_route(candidates: &[Candidate]) -> Result<Route, Refusal> {
    for candidate in candidates {
        if candidate.provider.api_type == Some(octosense_llm_config::ApiType::Anthropic) {
            continue;
        }
        if !candidate.provider.family.eq_ignore_ascii_case("openai") {
            continue;
        }
        let Some(key) = candidate
            .key
            .as_deref()
            .filter(|s| !s.is_empty() && !s.contains(['\r', '\n']))
        else {
            continue;
        };
        let Some(base) = crate::model::effective_base_url(&candidate.provider) else {
            continue;
        };
        let Ok(mut url) = Url::parse(&base) else {
            continue;
        };
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            continue;
        }
        let path = url.path().trim_end_matches('/');
        if path.ends_with("/anthropic") {
            continue;
        }
        let path = path.strip_suffix("/v1").unwrap_or(path).to_string();
        url.set_path(&path);
        let root = url.as_str().trim_end_matches('/');
        return Ok(Route {
            url: format!("{root}/v1/audio/transcriptions"),
            key: key.to_string(),
        });
    }
    Err(Refusal::new(
        Code::NoProvider,
        "Voice transcription requires an OpenAI provider in AI Providers.",
    ))
}

fn validate_wav(wav: &[u8]) -> Result<(), Refusal> {
    if wav.len() < 44 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return Err(Refusal::new(
            Code::BadRequest,
            "Voice recording must be valid WAV audio.",
        ));
    }
    if wav.len() > MAX_AUDIO_BYTES {
        return Err(Refusal::new(
            Code::TooLarge,
            "Voice recording is too long (maximum 60 seconds).",
        ));
    }
    Ok(())
}

fn clean_prompt(prompt: Option<&str>) -> Option<String> {
    let raw = prompt?.trim();
    if raw.is_empty() {
        return None;
    }
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control() || *c == ' ' || *c == '\n')
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.len() <= MAX_PROMPT_BYTES {
        return Some(trimmed.to_string());
    }
    let mut end = MAX_PROMPT_BYTES;
    while end > 0 && !trimmed.is_char_boundary(end) {
        end -= 1;
    }
    Some(trimmed[..end].to_string())
}

pub(crate) fn build_multipart(
    boundary: &str,
    model: &str,
    wav: &[u8],
    prompt: Option<&str>,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(wav.len() + 512);
    let push_field = |buf: &mut Vec<u8>, name: &str, value: &str| {
        buf.extend_from_slice(b"--");
        buf.extend_from_slice(boundary.as_bytes());
        buf.extend_from_slice(b"\r\nContent-Disposition: form-data; name=\"");
        buf.extend_from_slice(name.as_bytes());
        buf.extend_from_slice(b"\"\r\n\r\n");
        buf.extend_from_slice(value.as_bytes());
        buf.extend_from_slice(b"\r\n");
    };
    push_field(&mut out, "model", model);
    push_field(&mut out, "response_format", "json");
    if let Some(hint) = prompt {
        push_field(&mut out, "prompt", hint);
    }
    out.extend_from_slice(b"--");
    out.extend_from_slice(boundary.as_bytes());
    out.extend_from_slice(
        b"\r\nContent-Disposition: form-data; name=\"file\"; filename=\"voice.wav\"\r\nContent-Type: audio/wav\r\n\r\n",
    );
    out.extend_from_slice(wav);
    out.extend_from_slice(b"\r\n--");
    out.extend_from_slice(boundary.as_bytes());
    out.extend_from_slice(b"--\r\n");
    out
}

fn is_model_not_found(status: u16, body: &[u8]) -> bool {
    if status != 400 && status != 404 {
        return false;
    }
    let Ok(text) = std::str::from_utf8(body) else {
        return false;
    };
    let lower = text.to_ascii_lowercase();
    lower.contains("model_not_found")
        || (lower.contains("model")
            && (lower.contains("does not exist")
                || lower.contains("not found")
                || lower.contains("not supported")
                || lower.contains("invalid")))
}

fn parse_transcript(body: &[u8]) -> Result<String, Refusal> {
    let value: Value = serde_json::from_slice(body).map_err(|_| {
        Refusal::new(
            Code::InvalidOutput,
            "Speech transcription returned an unexpected response.",
        )
    })?;
    let text = value["text"]
        .as_str()
        .ok_or_else(|| {
            Refusal::new(
                Code::InvalidOutput,
                "Speech transcription response was missing text.",
            )
        })?
        .trim()
        .to_string();
    if text.is_empty() {
        return Err(Refusal::new(
            Code::InvalidOutput,
            "No speech detected. Please try speaking again.",
        ));
    }
    Ok(text)
}

pub(crate) fn run(
    candidates: &[Candidate],
    wav: &[u8],
    prompt: Option<&str>,
    transport: &dyn BinaryTransport,
) -> Result<String, Refusal> {
    validate_wav(wav)?;
    let route = select_route(candidates)?;
    let hint = clean_prompt(prompt);
    let models = [PRIMARY_MODEL, FALLBACK_MODEL];
    for (idx, model) in models.iter().enumerate() {
        let boundary = format!("octosense-asr-{}", uuid::Uuid::new_v4().simple());
        let body = build_multipart(&boundary, model, wav, hint.as_deref());
        let headers = vec![
            (
                "Authorization".to_string(),
                format!("Bearer {}", route.key),
            ),
            (
                "Content-Type".to_string(),
                format!("multipart/form-data; boundary={boundary}"),
            ),
        ];
        let (status, response_bytes) = transport
            .post_bytes(&route.url, &headers, &body)
            .map_err(|msg| Refusal::new(Code::Provider, msg))?;
        if (200..300).contains(&status) {
            return parse_transcript(&response_bytes);
        }
        if idx == 0 && is_model_not_found(status, &response_bytes) {
            continue;
        }
        let reason = probe::status_reason(status);
        let detail = probe::describe_response(status, &response_bytes, Some(&route.key));
        return Err(Refusal {
            code: Code::Provider,
            message: format!("Speech transcription failed ({reason})."),
            detail,
        });
    }
    Err(Refusal::new(
        Code::Provider,
        "Speech transcription failed.",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use octosense_llm_config::{ApiType, Provider};
    use std::sync::Mutex;

    fn sample_wav() -> Vec<u8> {
        let mut wav = vec![0u8; 64];
        wav[0..4].copy_from_slice(b"RIFF");
        wav[4..8].copy_from_slice(&(56u32).to_le_bytes());
        wav[8..12].copy_from_slice(b"WAVE");
        wav
    }

    fn openai_candidate(base_url: Option<&str>, key: Option<&str>) -> Candidate {
        let mut provider = Provider::new("openai", Some("gpt-6.2-astra".into()));
        provider.base_url = base_url.map(str::to_string);
        provider.api_type = Some(ApiType::Responses);
        Candidate {
            provider,
            key: key.map(str::to_string),
        }
    }

    struct MockBinary {
        calls: Mutex<Vec<(String, Vec<(String, String)>, Vec<u8>)>>,
        replies: Mutex<Vec<Result<(u16, Vec<u8>), String>>>,
    }

    impl MockBinary {
        fn new(replies: Vec<Result<(u16, Vec<u8>), String>>) -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                replies: Mutex::new(replies),
            }
        }
    }

    impl BinaryTransport for MockBinary {
        fn post_bytes(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &[u8],
        ) -> Result<(u16, Vec<u8>), String> {
            self.calls
                .lock()
                .unwrap()
                .push((url.to_string(), headers.to_vec(), body.to_vec()));
            self.replies.lock().unwrap().remove(0)
        }
    }

    #[test]
    fn openai_route_normalizes_v1_and_transcribes_with_gpt_transcribe() {
        let candidates = vec![openai_candidate(
            Some("https://api.openai.com/v1"),
            Some("sk-test-secret-key"),
        )];
        let mock = MockBinary::new(vec![Ok((
            200,
            br#"{"text":"Make the ocean header taller and darker blue."}"#.to_vec(),
        ))]);
        let text = run(
            &candidates,
            &sample_wav(),
            Some("Active app: Hydrate (dev.studio.hydrate)"),
            &mock,
        )
        .unwrap();
        assert_eq!(text, "Make the ocean header taller and darker blue.");

        let calls = mock.calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "https://api.openai.com/v1/audio/transcriptions");
        let body = String::from_utf8_lossy(&calls[0].2);
        assert!(body.contains("name=\"model\"\r\n\r\ngpt-transcribe\r\n"));
        assert!(body.contains("name=\"response_format\"\r\n\r\njson\r\n"));
        assert!(body.contains("Active app: Hydrate (dev.studio.hydrate)"));
        assert!(body.contains("filename=\"voice.wav\""));
    }

    #[test]
    fn falls_back_once_on_model_not_found_and_never_retries_auth_error() {
        let candidates = vec![openai_candidate(None, Some("sk-test-secret-key"))];
        let mock = MockBinary::new(vec![
            Ok((
                404,
                br#"{"error":{"code":"model_not_found","message":"The model gpt-transcribe does not exist"}}"#.to_vec(),
            )),
            Ok((200, br#"{"text":"Switch to dark mode"}"#.to_vec())),
        ]);
        let text = run(&candidates, &sample_wav(), None, &mock).unwrap();
        assert_eq!(text, "Switch to dark mode");
        let calls = mock.calls.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert!(String::from_utf8_lossy(&calls[1].2).contains("gpt-4o-mini-transcribe"));

        let auth_mock = MockBinary::new(vec![Ok((
            401,
            br#"{"error":{"message":"Incorrect API key sk-test-secret-key"}}"#.to_vec(),
        ))]);
        let err = run(&candidates, &sample_wav(), None, &auth_mock).unwrap_err();
        assert_eq!(err.code, Code::Provider);
        assert!(!err.message.contains("sk-test-secret-key"));
        assert!(err
            .detail
            .as_deref()
            .is_none_or(|d| !d.contains("sk-test-secret-key")));
        assert_eq!(auth_mock.calls.lock().unwrap().len(), 1);
    }

    #[test]
    fn rejects_non_openai_invalid_wav_and_empty_transcript() {
        let mut ds_provider = Provider::new("deepseek", Some("deepseek-chat".into()));
        ds_provider.base_url = Some("https://api.deepseek.com/v1".into());
        ds_provider.api_type = Some(ApiType::OpenAi);
        let deepseek = vec![Candidate {
            provider: ds_provider,
            key: Some("ds-key".into()),
        }];
        let mock = MockBinary::new(vec![]);
        assert_eq!(
            run(&deepseek, &sample_wav(), None, &mock).unwrap_err().code,
            Code::NoProvider
        );

        let openai = vec![openai_candidate(None, Some("sk-key"))];
        assert_eq!(
            run(&openai, b"not-wav", None, &mock).unwrap_err().code,
            Code::BadRequest
        );
        let empty_mock = MockBinary::new(vec![Ok((200, br#"{"text":"   "}"#.to_vec()))]);
        assert_eq!(
            run(&openai, &sample_wav(), None, &empty_mock)
                .unwrap_err()
                .code,
            Code::InvalidOutput
        );
    }
}
