use std::collections::HashMap;
use std::str::FromStr;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use axum::extract::Request;
use axum::http::header::{HeaderName, HeaderValue};
use axum::middleware::Next;
use axum::response::Response;
use opentelemetry::KeyValue;
use opentelemetry::trace::TracerProvider as _;
use opentelemetry_otlp::{
    Protocol, SpanExporter, WithExportConfig, WithHttpConfig, WithTonicConfig,
};
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::trace::SdkTracerProvider;
use tonic::metadata::{MetadataKey, MetadataMap, MetadataValue};
use tracing::Instrument;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use uuid::Uuid;
use zhermex_core::config::{LogFormat, OtlpConfig, OtlpProtocol};

pub const REQUEST_ID_HEADER: &str = "x-request-id";
pub const MAX_CAPTURED_CONTENT_CHARS: usize = 8_000;

#[derive(Debug, Clone)]
pub struct RequestId(pub String);

/// Populated by `AuthContext` during request handling so `http.request.completed`
/// can include authenticated `user_id` and `profile` directly as event fields.
#[derive(Debug, Clone, Default)]
pub struct RequestAuthInfo(pub Arc<OnceLock<(String, String)>>);

impl RequestAuthInfo {
    pub fn record(&self, user_id: &str, profile: &str) {
        let _ = self.0.set((user_id.to_string(), profile.to_string()));
    }

    pub fn get(&self) -> (&str, &str) {
        self.0
            .get()
            .map(|(u, p)| (u.as_str(), p.as_str()))
            .unwrap_or(("", ""))
    }
}

/// Holds the active OpenTelemetry `SdkTracerProvider` (when OTLP is enabled)
/// and flushes/shuts it down cleanly when dropped.
pub struct TelemetryGuard {
    provider: Option<SdkTracerProvider>,
}

impl TelemetryGuard {
    pub fn disabled() -> Self {
        Self { provider: None }
    }

    pub fn is_otlp_active(&self) -> bool {
        self.provider.is_some()
    }

    pub fn shutdown(mut self) {
        if let Some(provider) = self.provider.take()
            && let Err(err) = provider.shutdown()
        {
            eprintln!("zhermex: failed to shutdown OpenTelemetry tracer provider: {err}");
        }
    }
}

impl Drop for TelemetryGuard {
    fn drop(&mut self) {
        if let Some(provider) = self.provider.take() {
            let _ = provider.shutdown();
        }
    }
}

pub fn default_env_filter() -> EnvFilter {
    EnvFilter::try_from_env("ZHERMEX_LOG")
        .or_else(|_| EnvFilter::try_from_default_env())
        .unwrap_or_else(|_| EnvFilter::new("zhermex=info,tower_http=info"))
}

#[derive(Clone, Copy, Default)]
enum LogWriter {
    #[default]
    Stdout,
    Stderr,
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogWriter {
    type Writer = Box<dyn std::io::Write + 'a>;

    fn make_writer(&'a self) -> Self::Writer {
        match self {
            LogWriter::Stdout => Box::new(std::io::stdout()),
            LogWriter::Stderr => Box::new(std::io::stderr()),
        }
    }
}

/// Initializes `tracing` with either `compact` or `json` output and an optional
/// opt-in OpenTelemetry OTLP trace exporter (`http_protobuf` or `grpc`).
///
/// When `otlp` is `None` or `enabled == false`, no OTel layer is registered
/// (zero overhead).
pub fn init_telemetry(format: LogFormat, otlp: Option<&OtlpConfig>) -> TelemetryGuard {
    init_telemetry_with_writer(format, otlp, LogWriter::Stdout)
}

/// Same as [`init_telemetry`], but writes logs to `stderr` so CLI commands can
/// keep `stdout` clean for machine-readable or markdown output.
pub fn init_telemetry_stderr(format: LogFormat, otlp: Option<&OtlpConfig>) -> TelemetryGuard {
    init_telemetry_with_writer(format, otlp, LogWriter::Stderr)
}

fn init_telemetry_with_writer(
    format: LogFormat,
    otlp: Option<&OtlpConfig>,
    writer: LogWriter,
) -> TelemetryGuard {
    let filter = default_env_filter();

    let (provider, otlp_warn) = match otlp {
        Some(cfg) if cfg.enabled => match build_otlp_tracer_provider(cfg) {
            Ok(p) => (Some(p), None),
            Err(err) => (None, Some(err)),
        },
        _ => (None, None),
    };

    match format {
        LogFormat::Compact => {
            let otel_layer = provider
                .as_ref()
                .map(|p| tracing_opentelemetry::layer().with_tracer(p.tracer("zhermex")));
            let fmt_layer = tracing_subscriber::fmt::layer()
                .with_target(false)
                .with_writer(writer)
                .compact();
            tracing_subscriber::registry()
                .with(filter)
                .with(fmt_layer)
                .with(otel_layer)
                .init();
        }
        LogFormat::Json => {
            let otel_layer = provider
                .as_ref()
                .map(|p| tracing_opentelemetry::layer().with_tracer(p.tracer("zhermex")));
            let fmt_layer = tracing_subscriber::fmt::layer()
                .with_target(true)
                .with_ansi(false)
                .with_writer(writer)
                .json()
                .flatten_event(true)
                .with_current_span(true)
                .with_span_list(false);
            tracing_subscriber::registry()
                .with(filter)
                .with(fmt_layer)
                .with(otel_layer)
                .init();
        }
    }

    if let Some(warn) = otlp_warn {
        tracing::warn!(error = %warn, "OTLP trace export disabled due to configuration error");
    } else if let Some(cfg) = otlp
        && cfg.enabled
        && provider.is_some()
    {
        tracing::info!(
            protocol = %cfg.protocol,
            service_name = %cfg.resolved_service_name(),
            capture_content = cfg.capture_content,
            "OpenTelemetry OTLP trace export enabled"
        );
    }

    TelemetryGuard { provider }
}

pub fn normalize_http_traces_endpoint(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.ends_with("/v1/traces") || trimmed.ends_with("/traces") {
        trimmed.to_string()
    } else {
        format!("{trimmed}/v1/traces")
    }
}

pub fn build_otlp_tracer_provider(cfg: &OtlpConfig) -> Result<SdkTracerProvider, String> {
    let raw_endpoint = cfg.resolved_endpoint();
    if raw_endpoint.is_empty() {
        return Err(
            "observability.otlp.endpoint is empty (set endpoint or OTEL_EXPORTER_OTLP_ENDPOINT)"
                .to_string(),
        );
    }

    let resolved_headers = cfg.resolved_headers();
    let exporter = match cfg.protocol {
        OtlpProtocol::HttpProtobuf => {
            let endpoint = normalize_http_traces_endpoint(&raw_endpoint);
            let headers: HashMap<String, String> = resolved_headers.into_iter().collect();
            let mut builder = SpanExporter::builder()
                .with_http()
                .with_protocol(Protocol::HttpBinary)
                .with_endpoint(endpoint)
                .with_timeout(Duration::from_secs(10));
            if !headers.is_empty() {
                builder = builder.with_headers(headers);
            }
            builder
                .build()
                .map_err(|e| format!("failed to build OTLP HTTP/protobuf span exporter: {e}"))?
        }
        OtlpProtocol::Grpc => {
            let mut metadata = MetadataMap::new();
            for (k, v) in resolved_headers {
                let key = MetadataKey::from_str(&k.to_ascii_lowercase())
                    .map_err(|e| format!("invalid gRPC metadata key '{k}': {e}"))?;
                let val = MetadataValue::try_from(v.as_str())
                    .map_err(|e| format!("invalid gRPC metadata value for '{k}': {e}"))?;
                metadata.insert(key, val);
            }
            let mut builder = SpanExporter::builder()
                .with_tonic()
                .with_endpoint(raw_endpoint)
                .with_timeout(Duration::from_secs(10));
            if !metadata.is_empty() {
                builder = builder.with_metadata(metadata);
            }
            builder
                .build()
                .map_err(|e| format!("failed to build OTLP gRPC span exporter: {e}"))?
        }
    };

    let resource = Resource::builder()
        .with_service_name(cfg.resolved_service_name())
        .with_attribute(KeyValue::new("service.version", env!("CARGO_PKG_VERSION")))
        .build();

    let provider = SdkTracerProvider::builder()
        .with_batch_exporter(exporter)
        .with_resource(resource)
        .build();

    Ok(provider)
}

/// Axum middleware that generates or propagates `X-Request-Id` on every request,
/// creates the root `http_request` tracing span, and echoes `X-Request-Id` on the response.
pub async fn request_correlation_middleware(mut req: Request, next: Next) -> Response {
    let incoming_id = req
        .headers()
        .get(REQUEST_ID_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| {
            !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| (0x21..=0x7e).contains(&b))
        })
        .map(str::to_string);

    let request_id = incoming_id.unwrap_or_else(|| Uuid::now_v7().to_string());
    let auth_info = RequestAuthInfo::default();
    req.extensions_mut().insert(RequestId(request_id.clone()));
    req.extensions_mut().insert(auth_info.clone());

    let method = req.method().as_str().to_string();
    let path = req.uri().path().to_string();
    let is_api = path.starts_with("/api/");

    let span = tracing::info_span!(
        "http_request",
        otel.name = %format!("{method} {path}"),
        request_id = %request_id,
        method = %method,
        uri = %path,
        user_id = tracing::field::Empty,
        profile = tracing::field::Empty,
        status = tracing::field::Empty,
        latency_ms = tracing::field::Empty,
    );

    let started = Instant::now();
    let mut response = next.run(req).instrument(span.clone()).await;
    let status = response.status().as_u16();
    let latency_ms = started.elapsed().as_millis() as u64;

    span.record("status", status);
    span.record("latency_ms", latency_ms);

    let (user_id, profile) = auth_info.get();

    span.in_scope(|| {
        if status >= 500 {
            tracing::error!(
                event = "http.request.completed",
                request_id = %request_id,
                user_id = %user_id,
                profile = %profile,
                method = %method,
                path = %path,
                status,
                latency_ms,
                "http.request.completed"
            );
        } else if is_api {
            tracing::info!(
                event = "http.request.completed",
                request_id = %request_id,
                user_id = %user_id,
                profile = %profile,
                method = %method,
                path = %path,
                status,
                latency_ms,
                "http.request.completed"
            );
        } else {
            tracing::debug!(
                event = "http.request.completed",
                request_id = %request_id,
                user_id = %user_id,
                profile = %profile,
                method = %method,
                path = %path,
                status,
                latency_ms,
                "http.request.completed"
            );
        }
    });

    if let Ok(header_val) = HeaderValue::from_str(&request_id) {
        response
            .headers_mut()
            .insert(HeaderName::from_static(REQUEST_ID_HEADER), header_val);
    }

    response
}

/// Extracts the MCP server slug from a prefixed MCP tool name (`mcp__<server>__<tool>`).
pub fn extract_mcp_server(tool_name: &str) -> Option<&str> {
    let rest = tool_name.strip_prefix("mcp__")?;
    let (server, _tool) = rest.split_once("__")?;
    (!server.is_empty()).then_some(server)
}

/// Clips captured content to a safe character budget when `capture_content: true`.
pub fn clip_trace_content(input: &str, max_chars: usize) -> String {
    if input.chars().count() <= max_chars {
        input.to_string()
    } else {
        let mut clipped: String = input.chars().take(max_chars).collect();
        clipped.push_str("...[truncated]");
        clipped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_otlp_http_traces_endpoint() {
        assert_eq!(
            normalize_http_traces_endpoint("http://localhost:4318"),
            "http://localhost:4318/v1/traces"
        );
        assert_eq!(
            normalize_http_traces_endpoint("https://cloud.langfuse.com/api/public/otel/"),
            "https://cloud.langfuse.com/api/public/otel/v1/traces"
        );
        assert_eq!(
            normalize_http_traces_endpoint("http://localhost:4318/v1/traces"),
            "http://localhost:4318/v1/traces"
        );
        assert_eq!(normalize_http_traces_endpoint("  "), "");
    }

    #[test]
    fn extracts_mcp_server_from_tool_name() {
        assert_eq!(
            extract_mcp_server("mcp__donsetch__search"),
            Some("donsetch")
        );
        assert_eq!(
            extract_mcp_server("mcp__bladebro__open_url"),
            Some("bladebro")
        );
        assert_eq!(extract_mcp_server("read_file"), None);
        assert_eq!(extract_mcp_server("mcp____broken"), None);
    }

    #[test]
    fn rejects_empty_otlp_endpoint() {
        let cfg = OtlpConfig {
            enabled: true,
            endpoint: String::new(),
            ..OtlpConfig::default()
        };
        if std::env::var("OTEL_EXPORTER_OTLP_ENDPOINT").is_err() {
            assert!(build_otlp_tracer_provider(&cfg).is_err());
        }
    }

    #[test]
    fn json_format_exposes_top_level_event_and_correlation_fields() {
        use std::io::Write;
        use std::sync::{Arc, Mutex};

        #[derive(Clone, Default)]
        struct BufWriter(Arc<Mutex<Vec<u8>>>);

        impl Write for BufWriter {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        let buf = BufWriter::default();
        let make = {
            let b = buf.clone();
            move || b.clone()
        };

        let subscriber = tracing_subscriber::registry().with(
            tracing_subscriber::fmt::layer()
                .with_writer(make)
                .with_target(true)
                .with_ansi(false)
                .json()
                .flatten_event(true)
                .with_current_span(true)
                .with_span_list(false),
        );

        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(
                event = "run.started",
                request_id = "req-test-1",
                run_id = "run-test-1",
                session_id = "sess-test-1",
                profile = "default",
                user_id = "user-test-1",
                source = "chat",
                "run.started"
            );
        });

        let raw = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        let line = raw.lines().next().expect("expected one JSON log line");
        let parsed: serde_json::Value = serde_json::from_str(line).unwrap();
        assert_eq!(parsed["event"], "run.started");
        assert_eq!(parsed["request_id"], "req-test-1");
        assert_eq!(parsed["run_id"], "run-test-1");
        assert_eq!(parsed["session_id"], "sess-test-1");
        assert_eq!(parsed["profile"], "default");
        assert_eq!(parsed["user_id"], "user-test-1");
        assert_eq!(parsed["source"], "chat");
    }
}
