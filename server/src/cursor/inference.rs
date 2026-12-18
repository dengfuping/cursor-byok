//! Runs `aiserver.v1.InferenceService` invocations against configured providers.
//!
//! The agent host sends the whole model request in `invoke_model` (messages plus
//! tool definitions) and expects the answer as `invocation_response` frames.
//! Request projection lives in `inference/request.rs`; stream encoding and the
//! canonical `response_info` live in `inference/response.rs`.
use std::sync::Arc;

use crate::{
    cursor::{protocol::proto::inference::v1 as pb, transport::InferenceHub},
    model::{ModelInvocation, ModelSpec},
    provider::Provider,
    store::Store,
    Error, Result,
};

use pb::inference_stream_response::Response;
use pb::run_inference_server_message::Message as Server;

mod request;
mod response;
mod values;

/// One model call requested by the agent host.
pub struct Invocation {
    pub request_id: String,
    pub invocation_id: String,
    pub conversation_id: String,
    /// Model named in `run_ready`; `invoke_model` carries no model of its own.
    pub resolved_model: Option<String>,
    /// Requested model from the run handshake, including context and reasoning parameters.
    pub requested_model: Option<pb::InferenceRequestedModel>,
    pub request: pb::InferenceStreamRequest,
}

/// Streams the provider answer for one invocation back to the agent host.
pub async fn run(
    store: Store,
    provider: Arc<dyn Provider>,
    hub: InferenceHub,
    invocation: Invocation,
) -> Result<()> {
    let model_id = requested_model(&invocation.request)
        .or(invocation.resolved_model.clone())
        .ok_or_else(|| Error::Protocol("RunInference invocation does not select a model".into()))?;
    // The agent host asks for `default` when the conversation has no explicit
    // model; BYOK answers with the first configured model, exactly the one the
    // desktop app lists first.
    let config = match resolve_config(&store, &model_id).await? {
        Some(config) => config,
        None => return Err(Error::Protocol(format!("unknown BYOK model: {model_id}"))),
    };
    tracing::info!(
        model = %config.model_id,
        name = %config.display_name,
        "run inference resolved model"
    );
    // The provider router resolves a model by its stored hash; the upstream model
    // id is filled in from that record.
    let mut model = ModelSpec::new(config.model_hash.clone());
    config.configure(&mut model);

    let request = request::build_model_request(
        &invocation.request,
        model,
        config.provider_type(),
        invocation.requested_model.as_ref(),
    )?;
    let context_window_tokens = request.model.context_window_tokens;
    let model_invocation = ModelInvocation {
        call_id: invocation.invocation_id.clone(),
        run_id: invocation.request_id.clone(),
        conversation_id: invocation.conversation_id.clone(),
        provider_call_index: 0,
        request,
    };

    let request_id = invocation.request_id;
    let invocation_id = invocation.invocation_id;
    let cancellation = hub.register_invocation(&request_id, &invocation_id).await;
    publish_invocation_id(&hub, &request_id, &invocation_id).await;

    let stream = provider.stream(model_invocation, cancellation.clone());
    response::consume(
        stream,
        hub,
        request_id,
        invocation_id,
        config.model_id,
        context_window_tokens,
        cancellation,
    )
    .await
}

/// Decodes the `InferenceStreamRequest` of an invoke_model frame, including a
/// gzip-compressed body when the client selects it from the advertised encodings.
pub fn decode_invoke_request(
    invoke: &pb::RunInferenceInvokeModel,
) -> Result<Option<pb::InferenceStreamRequest>> {
    if let Some(request) = &invoke.request {
        return Ok(Some(request.clone()));
    }
    let Some(compressed) = &invoke.compressed_request else {
        return Ok(None);
    };
    let encoding = pb::RunInferenceRequestEncoding::try_from(compressed.encoding)
        .unwrap_or(pb::RunInferenceRequestEncoding::Unspecified);
    const MAX_DECODED_BYTES: usize = 16 * 1024 * 1024;
    if compressed.decoded_size as usize > MAX_DECODED_BYTES {
        return Err(Error::Protocol(
            "compressed inference request is too large".into(),
        ));
    }
    let bytes = match encoding {
        pb::RunInferenceRequestEncoding::Gzip => {
            use std::io::Read;
            let mut output = Vec::with_capacity(compressed.decoded_size as usize);
            flate2::read::GzDecoder::new(compressed.data.as_slice())
                .take(MAX_DECODED_BYTES as u64 + 1)
                .read_to_end(&mut output)
                .map_err(|error| {
                    Error::Protocol(format!("invalid gzip inference request: {error}"))
                })?;
            if output.len() > MAX_DECODED_BYTES {
                return Err(Error::Protocol(
                    "compressed inference request is too large".into(),
                ));
            }
            output
        }
        pb::RunInferenceRequestEncoding::Zstd => {
            return Err(Error::Protocol(
                "zstd inference request compression is not supported".into(),
            ));
        }
        pb::RunInferenceRequestEncoding::Unspecified => {
            return Err(Error::Protocol(
                "compressed inference request has no encoding".into(),
            ));
        }
    };
    use prost::Message;
    let request = pb::InferenceStreamRequest::decode(bytes.as_slice()).map_err(|error| {
        Error::Protocol(format!("invalid compressed inference request: {error}"))
    })?;
    Ok(Some(request))
}

pub(crate) async fn resolve_config(
    store: &Store,
    model_id: &str,
) -> Result<Option<crate::model::ModelConfig>> {
    if !model_id.is_empty() && model_id != "default" {
        return store.model(model_id).await;
    }
    Ok(store.models().await?.into_iter().next())
}

/// Builds the handshake the client uses for prompt shaping and context handling.
pub fn run_ready(
    _request: &pb::RunInferenceRunRequest,
    resolved: Option<&pb::InferenceRequestedModel>,
    config: Option<&crate::model::ModelConfig>,
) -> pb::RunInferenceRunReady {
    let context_window = context_window(resolved, config);
    let vendor = model_vendor(resolved, config);
    let model_name = config
        .map(|config| config.model_id.clone())
        .or_else(|| resolved.map(|model| model.model_id.clone()))
        .unwrap_or_default();
    let lower = model_name.to_ascii_lowercase();
    let is_claude = vendor == "anthropic";
    let is_gpt = lower.contains("gpt") || lower.contains("codex");
    let flavor = if is_claude {
        "anthropic-explicit"
    } else if is_gpt {
        "openai-compact"
    } else {
        "generic"
    };
    pb::RunInferenceRunReady {
        resolved_model: resolved.cloned(),
        supports_self_summary: true,
        self_summary_flavor: Some(flavor.into()),
        self_summary_include_transcript: true,
        routed_model_display_name: config.map(|config| config.display_name.clone()),
        prompt_model_metadata: Some(pb::RunInferencePromptModelMetadata {
            vendor: vendor.into(),
            prompt_version: "cursor-0226".into(),
            is_claude_4x: is_claude,
            is_gpt5_family: is_gpt,
            agent_token_limit: context_window.and_then(|value| i32::try_from(value).ok()),
            self_identity_name: "Cursor".into(),
            ..Default::default()
        }),
        summarization: summarization_config(resolved, context_window),
        accepts_client_heartbeat: true,
        accepts_agent_events: true,
        accepts_aborted_finish: true,
        accepts_subagent_model_resolution: true,
        // Transport optimizations (delta invocations / delta base seeds / speculative
        // prefill / client timing telemetry / tool-call event batches) stay unset: the
        // client then falls back to full invocations and never enters those paths.
        request_compression: Some(pb::RunInferenceRequestCompression {
            encodings: vec![pb::RunInferenceRequestEncoding::Gzip as i32],
            max_decoded_bytes: 16 * 1024 * 1024,
            treatment_percent: 100,
        }),
        ..Default::default()
    }
}

fn context_window(
    resolved: Option<&pb::InferenceRequestedModel>,
    config: Option<&crate::model::ModelConfig>,
) -> Option<u64> {
    resolved
        .and_then(|model| {
            model
                .parameters
                .iter()
                .find(|parameter| parameter.id == "context")
                .and_then(|parameter| crate::model::parse_token_count(&parameter.value))
        })
        .or_else(|| config.and_then(|config| config.context_window_tokens))
}

fn model_vendor(
    resolved: Option<&pb::InferenceRequestedModel>,
    config: Option<&crate::model::ModelConfig>,
) -> &'static str {
    if let Some(config) = config {
        if config.provider_type() == crate::model::ProviderType::Anthropic {
            return "anthropic";
        }
    }
    let name = resolved
        .map(|model| model.model_id.as_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if name.contains("claude") || name.contains("sonnet") || name.contains("opus") {
        "anthropic"
    } else if name.contains("gemini") {
        "google"
    } else {
        "openai"
    }
}

fn summarization_config(
    resolved: Option<&pb::InferenceRequestedModel>,
    context_window: Option<u64>,
) -> Option<pb::RunInferenceSummarizationConfig> {
    let model = resolved?.clone();
    const SCALE_WINDOW: u64 = 1_000_000;
    const DEFAULT_CHARS: u64 = 2_800_000;
    let chars = match context_window {
        Some(window) if window > 0 && window < SCALE_WINDOW => {
            DEFAULT_CHARS.saturating_mul(window) / SCALE_WINDOW
        }
        _ => DEFAULT_CHARS,
    };
    Some(pb::RunInferenceSummarizationConfig {
        model: Some(model),
        is_fallback_to_main_model: true,
        max_prompt_chars: i32::try_from(chars).unwrap_or(i32::MAX),
        background: Some(pb::RunInferenceBackgroundSummarizationConfig {
            unused_tokens_threshold_to_start: Some(10_000),
            unused_percent_tokens_threshold_to_start: Some(0.1),
            unused_tokens_threshold_to_persist: Some(10_000),
            unused_percent_tokens_threshold_to_persist: Some(0.1),
            require_trigger_threshold_for_mid_loop_persist: true,
            discard_on_error: true,
        }),
    })
}

pub fn resolve_subagent_models(
    request: &pb::RunInferenceResolveSubagentModels,
    models: &[crate::model::ModelConfig],
) -> pb::RunInferenceSubagentModelsResolved {
    let resolved = request
        .requested_models
        .iter()
        .map(|requested| {
            let resolved = models
                .iter()
                .find(|model| {
                    model.model_hash == *requested
                        || model.model_id == *requested
                        || model.display_name == *requested
                })
                .map(|model| model.model_hash.clone());
            pb::RunInferenceResolvedSubagentModel {
                requested: requested.clone(),
                resolved_slug: resolved,
                policy: None,
            }
        })
        .collect();
    pb::RunInferenceSubagentModelsResolved {
        resolution_id: request.resolution_id.clone(),
        models: resolved,
    }
}

fn requested_model(request: &pb::InferenceStreamRequest) -> Option<String> {
    request
        .model_id
        .clone()
        .filter(|model| !model.is_empty())
        .or_else(|| {
            request
                .requested_model
                .as_ref()
                .map(|model| model.model_id.clone())
                .filter(|model| !model.is_empty())
        })
}

async fn publish_invocation_id(hub: &InferenceHub, request_id: &str, invocation_id: &str) {
    let response = pb::InferenceStreamResponse {
        response: Some(Response::InvocationId(pb::InferenceInvocationIdInfo {
            invocation_id: invocation_id.into(),
        })),
        ..Default::default()
    };
    let frame = pb::RunInferenceServerMessage {
        message: Some(Server::InvocationResponse(
            pb::RunInferenceInvocationResponse {
                invocation_id: invocation_id.into(),
                response: Some(response),
            },
        )),
    };
    if let Err(error) = hub.publish(request_id, &frame).await {
        tracing::warn!(request_id, %error, "cannot publish inference invocation id");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ModelConfig, ModelType};

    fn requested(model_id: &str) -> pb::InferenceRequestedModel {
        pb::InferenceRequestedModel {
            model_id: model_id.into(),
            ..Default::default()
        }
    }

    fn model_config(model_type: ModelType, endpoint: &str) -> ModelConfig {
        ModelConfig {
            model_hash: String::new(),
            sort_order: 0,
            display_name: String::new(),
            group_name: None,
            model_type,
            base_url: "https://example.com/v1".into(),
            use_full_url: false,
            api_key: String::new(),
            tooltip_data: String::new(),
            model_id: "model".into(),
            reasoning_effort: None,
            openai_endpoint: endpoint.into(),
            openai_extra_params_enabled: false,
            openai_extra_params: serde_json::json!({}),
            custom_headers_enabled: false,
            custom_headers: serde_json::json!({}),
            anthropic_extra_params_enabled: false,
            anthropic_extra_params: serde_json::json!({}),
            context_window_tokens: None,
            max_completion_tokens: None,
            anthropic_max_tokens: None,
            anthropic_thinking_effort: None,
            thinking_budget_tokens: None,
            created_at_ms: 0,
            updated_at_ms: 0,
        }
    }

    #[test]
    fn model_vendor_uses_provider_type_then_name_keywords() {
        assert_eq!(model_vendor(None, None), "openai");
        assert_eq!(
            model_vendor(Some(&requested("claude-4-sonnet")), None),
            "anthropic"
        );
        assert_eq!(model_vendor(Some(&requested("my-OPUS")), None), "anthropic");
        assert_eq!(
            model_vendor(Some(&requested("gemini-2.5-pro")), None),
            "google"
        );
        assert_eq!(
            model_vendor(Some(&requested("gpt-5-codex")), None),
            "openai"
        );

        let anthropic = model_config(ModelType::Anthropic, "");
        assert_eq!(
            model_vendor(Some(&requested("gpt-5")), Some(&anthropic)),
            "anthropic",
            "anthropic config provider type must win over the model name"
        );
        let openai = model_config(ModelType::OpenAi, crate::model::OPENAI_CHAT_ENDPOINT);
        assert_eq!(
            model_vendor(Some(&requested("gpt-5")), Some(&openai)),
            "openai"
        );
    }

    #[test]
    fn run_ready_uses_provider_specific_self_summary_flavor() {
        let anthropic = run_ready(
            &pb::RunInferenceRunRequest::default(),
            Some(&requested("claude-4-sonnet")),
            None,
        );
        assert_eq!(
            anthropic.self_summary_flavor.as_deref(),
            Some("anthropic-explicit")
        );
        assert_eq!(
            anthropic.prompt_model_metadata.as_ref().unwrap().vendor,
            "anthropic"
        );
        assert!(anthropic.supports_self_summary);

        let compact = run_ready(
            &pb::RunInferenceRunRequest::default(),
            Some(&requested("gpt-5-codex")),
            None,
        );
        assert_eq!(
            compact.self_summary_flavor.as_deref(),
            Some("openai-compact")
        );

        let generic = run_ready(
            &pb::RunInferenceRunRequest::default(),
            Some(&requested("gemini-2.5-pro")),
            None,
        );
        assert_eq!(generic.self_summary_flavor.as_deref(), Some("generic"));
        assert_eq!(
            generic.prompt_model_metadata.as_ref().unwrap().vendor,
            "google"
        );
    }

    #[test]
    fn summary_prompt_chars_falls_back_to_default_without_a_scaled_window() {
        assert_eq!(
            summarization_config(Some(&requested("m")), None)
                .unwrap()
                .max_prompt_chars,
            2_800_000
        );
        assert_eq!(
            summarization_config(Some(&requested("m")), Some(0))
                .unwrap()
                .max_prompt_chars,
            2_800_000
        );
        assert_eq!(
            summarization_config(Some(&requested("m")), Some(1_000_000))
                .unwrap()
                .max_prompt_chars,
            2_800_000
        );
        assert!(summarization_config(None, Some(12000)).is_none());
    }
}
