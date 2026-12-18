//! RunInference request projection and response stream integration tests.
#![allow(clippy::too_many_lines)]

#[path = "support/fake_provider.rs"]
mod fake_provider;
#[path = "support/fixtures.rs"]
mod fixtures;

use std::sync::Arc;

use cursor_server::{
    cursor::{
        inference::{self, Invocation},
        protocol::proto::inference::v1 as pb,
        transport::InferenceHub,
    },
    model::{
        ContentPart, ModelConfigInput, ModelType, ProjectedContent, ProviderReplayState, Role,
        Usage, OPENAI_CHAT_ENDPOINT, OPENAI_RESPONSES_ENDPOINT,
    },
    provider::{FinishReason, ModelEvent},
};
use prost::Message;
use serde_json::{json, Value};

fn model_input(model_type: ModelType, endpoint: &str) -> ModelConfigInput {
    ModelConfigInput {
        sort_order: 0,
        display_name: "Example".into(),
        group_name: None,
        model_type,
        base_url: "https://example.com/v1".into(),
        use_full_url: false,
        api_key: "upstream".into(),
        tooltip_data: "test".into(),
        model_id: "qwen/model".into(),
        reasoning_effort: None,
        openai_endpoint: endpoint.into(),
        openai_extra_params_enabled: false,
        openai_extra_params: json!({}),
        custom_headers_enabled: false,
        custom_headers: json!({}),
        anthropic_extra_params_enabled: false,
        anthropic_extra_params: json!({}),
        context_window_tokens: Some(200_000),
        max_completion_tokens: None,
        anthropic_max_tokens: None,
        anthropic_thinking_effort: None,
        thinking_budget_tokens: None,
    }
}

fn prost_value(value: &Value) -> prost_types::Value {
    use prost_types::value::Kind;
    let kind = match value {
        Value::Null => Kind::NullValue(0),
        Value::Bool(value) => Kind::BoolValue(*value),
        Value::Number(value) => Kind::NumberValue(value.as_f64().unwrap_or_default()),
        Value::String(value) => Kind::StringValue(value.clone()),
        Value::Array(values) => Kind::ListValue(prost_types::ListValue {
            values: values.iter().map(prost_value).collect(),
        }),
        Value::Object(fields) => Kind::StructValue(prost_struct(fields)),
    };
    prost_types::Value { kind: Some(kind) }
}

fn prost_struct(fields: &serde_json::Map<String, Value>) -> prost_types::Struct {
    prost_types::Struct {
        fields: fields
            .iter()
            .map(|(key, value)| (key.clone(), prost_value(value)))
            .collect(),
    }
}

fn json_struct(value: Value) -> Option<prost_types::Struct> {
    value.as_object().map(prost_struct)
}

fn text_message(role: pb::InferenceMessageRole, text: &str) -> pb::InferenceCoreMessage {
    pb::InferenceCoreMessage {
        role: role as i32,
        content: Some(pb::inference_core_message::Content::Text(text.into())),
        ..Default::default()
    }
}

async fn server_frames(hub: &InferenceHub) -> Vec<pb::RunInferenceServerMessage> {
    let queued = hub.subscribe("request").await;
    queued
        .0
        .iter()
        .map(|frame| {
            pb::RunInferenceServerMessage::decode(&frame[5..]).expect("valid server frame")
        })
        .collect()
}

fn responses(frames: &[pb::RunInferenceServerMessage]) -> Vec<pb::InferenceStreamResponse> {
    frames
        .iter()
        .filter_map(|frame| match frame.message.as_ref() {
            Some(pb::run_inference_server_message::Message::InvocationResponse(response)) => {
                response.response.clone()
            }
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn tool_definitions_stream_tool_calls_and_emit_canonical_response_info() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call".into(),
        },
        ModelEvent::TextStart,
        ModelEvent::TextDelta("I will read it.".into()),
        ModelEvent::TextEnd,
        ModelEvent::ToolCallStart {
            index: 0,
            call_id: "call-1".into(),
            name: "Read".into(),
        },
        ModelEvent::ToolCallArgumentsDelta {
            index: 0,
            delta: "{\"path\":".into(),
        },
        ModelEvent::ToolCallArgumentsDelta {
            index: 0,
            delta: "\"a.ts\"}".into(),
        },
        ModelEvent::ToolCallEnd { index: 0 },
        ModelEvent::Usage(Usage {
            input_tokens: Some(10),
            context_input_tokens: Some(12),
            output_tokens: Some(3),
            total_tokens: None,
            cache_read_tokens: Some(4),
            cache_write_tokens: Some(5),
            reasoning_tokens: Some(1),
        }),
        ModelEvent::Done(FinishReason::ToolUse),
    ]);
    let hub = InferenceHub::default();
    let request = pb::InferenceStreamRequest {
        messages: vec![
            text_message(pb::InferenceMessageRole::System, "system rules"),
            text_message(pb::InferenceMessageRole::User, "read a.ts"),
        ],
        tools: vec![pb::InferenceAgentTool {
            name: "Read".into(),
            description: "Read a file".into(),
            parameters: json_struct(json!({
                "type": "object",
                "properties": {"path": {"type": "string"}},
                "required": ["path"]
            })),
            ..Default::default()
        }],
        model_config: Some(pb::InferenceModelConfig {
            max_tokens: Some(4096),
            ..Default::default()
        }),
        ..Default::default()
    };
    inference::run(
        store.clone(),
        Arc::new(provider.clone()),
        hub.clone(),
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request,
        },
    )
    .await
    .unwrap();

    let requests = provider.requests();
    assert_eq!(requests.len(), 1);
    let projected = &requests[0];
    assert_eq!(projected.prompt.instructions, "system rules");
    assert_eq!(projected.prompt.tools.len(), 1);
    assert_eq!(projected.prompt.tools[0].name, "Read");
    assert_eq!(
        projected.prompt.tools[0].parameters,
        json!({"type":"object","properties":{"path":{"type":"string"}},"required":["path"]})
    );
    assert_eq!(projected.model.max_output_tokens, Some(4096));
    assert_eq!(projected.history.len(), 1);

    let frames = server_frames(&hub).await;
    let inner = responses(&frames);
    let text: String = inner
        .iter()
        .filter_map(|response| match response.response.as_ref() {
            Some(pb::inference_stream_response::Response::TextPart(part)) if !part.is_final => {
                Some(part.text.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(text, "I will read it.");
    assert!(inner.iter().any(|response| matches!(
        response.response.as_ref(),
        Some(pb::inference_stream_response::Response::TextPart(part)) if part.is_final
    )));
    let streamed_arguments: String = inner
        .iter()
        .filter_map(|response| match response.response.as_ref() {
            Some(pb::inference_stream_response::Response::ToolCallPart(part))
                if !part.is_complete =>
            {
                Some(part.args.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(streamed_arguments, "{\"path\":\"a.ts\"}");
    assert!(inner.iter().any(|response| matches!(
        response.response.as_ref(),
        Some(pb::inference_stream_response::Response::ToolCallPart(part))
            if part.is_complete && part.args == "{\"path\":\"a.ts\"}" && part.tool_call_id == "call-1"
    )));

    let info = inner
        .iter()
        .find_map(|response| match response.response.as_ref() {
            Some(pb::inference_stream_response::Response::ResponseInfo(info)) => Some(info),
            _ => None,
        })
        .expect("response_info");
    let message = &info.messages[0];
    assert_eq!(message.content.as_deref(), Some("I will read it."));
    assert_eq!(message.tool_calls.len(), 1);
    assert_eq!(message.tool_calls[0].tool_call_id, "call-1");
    assert_eq!(message.tool_calls[0].tool_name, "Read");
    assert_eq!(
        message.tool_calls[0].args.as_ref().unwrap().fields["path"],
        prost_value(&json!("a.ts"))
    );
    assert_eq!(message.assistant_part_order, Vec::<i32>::new());
    assert_eq!(message.assistant_text_parts, Vec::<String>::new());

    let extended = inner
        .iter()
        .find_map(|response| match response.response.as_ref() {
            Some(pb::inference_stream_response::Response::ExtendedUsage(usage)) => Some(usage),
            _ => None,
        })
        .expect("extended usage");
    assert_eq!(extended.input_tokens, 10);
    assert_eq!(extended.output_tokens, 3);
    assert_eq!(extended.cache_read_tokens, 4);
    assert_eq!(extended.cache_write_tokens, 5);
    assert_eq!(extended.max_tokens, 200_000);
    assert_eq!(extended.context_input_tokens, Some(12));
    assert_eq!(extended.reasoning_tokens, Some(1));
    assert!(matches!(
        frames.last().and_then(|frame| frame.message.as_ref()),
        Some(pb::run_inference_server_message::Message::InvocationEnd(end)) if end.error.is_none()
    ));
}

#[tokio::test]
async fn assistant_reasoning_and_tool_results_project_into_provider_history() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::Anthropic, ""))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call".into(),
        },
        ModelEvent::Done(FinishReason::Stop),
    ]);
    let hub = InferenceHub::default();
    let assistant = pb::InferenceCoreMessage {
        role: pb::InferenceMessageRole::Assistant as i32,
        content: Some(pb::inference_core_message::Content::Text("answer".into())),
        reasoning_parts: vec![pb::InferenceReasoningPart {
            text: "thought".into(),
            signature: Some("sig-1".into()),
            ..Default::default()
        }],
        tool_calls: vec![pb::InferenceToolCall {
            tool_call_id: "call-1".into(),
            tool_name: "Read".into(),
            args: json_struct(json!({"path": "a.ts"})),
            raw_tool_call_args: None,
        }],
        ..Default::default()
    };
    let tool = pb::InferenceCoreMessage {
        role: pb::InferenceMessageRole::Tool as i32,
        content: Some(pb::inference_core_message::Content::ToolContent(
            pb::InferenceToolResultContent {
                parts: vec![pb::InferenceToolResultPart {
                    tool_call_id: "call-1".into(),
                    tool_name: "Read".into(),
                    result: Some(prost_value(&json!("file contents"))),
                    is_error: false,
                    experimental_content: Vec::new(),
                    provider_options: None,
                    cursor_tool_call_is_error: None,
                }],
            },
        )),
        ..Default::default()
    };
    let request = pb::InferenceStreamRequest {
        messages: vec![
            text_message(pb::InferenceMessageRole::System, "system"),
            text_message(pb::InferenceMessageRole::User, "question"),
            assistant,
            tool,
        ],
        ..Default::default()
    };
    inference::run(
        store.clone(),
        Arc::new(provider.clone()),
        hub.clone(),
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request,
        },
    )
    .await
    .unwrap();

    let requests = provider.requests();
    let history = &requests[0].history;
    assert_eq!(history.len(), 3);
    let ProjectedContent::Assistant {
        text,
        thinking,
        replay_state,
        calls,
    } = &history[1].content
    else {
        panic!("assistant projection expected");
    };
    assert_eq!(text, "answer");
    assert_eq!(thinking, "thought");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].call_id, "call-1");
    assert_eq!(calls[0].arguments, json!({"path": "a.ts"}));
    let state = replay_state.as_ref().expect("anthropic replay state");
    assert_eq!(state.provider_kind, "anthropic");
    assert_eq!(state.value["blocks"][0]["signature"], json!("sig-1"));
    let ProjectedContent::ToolResult(result) = &history[2].content else {
        panic!("tool result projection expected");
    };
    assert_eq!(result.call_id, "call-1");
    assert_eq!(result.content, "file contents");
    assert!(!result.is_error);
    assert_eq!(history[2].role, Role::Tool);
}

#[tokio::test]
async fn openai_responses_native_replay_state_round_trips_through_anthropic_native_content() {
    let state = ProviderReplayState {
        provider_kind: "openai_responses".into(),
        value: json!({"items": [{"type": "reasoning", "id": "rs_1", "encrypted_content": "enc"}]}),
    };
    let assistant = pb::InferenceCoreMessage {
        role: pb::InferenceMessageRole::Assistant as i32,
        content: Some(pb::inference_core_message::Content::Text("ok".into())),
        anthropic_native_content: Some(serde_json::to_string(&state).unwrap()),
        ..Default::default()
    };
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_RESPONSES_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call".into(),
        },
        ModelEvent::Done(FinishReason::Stop),
    ]);
    let hub = InferenceHub::default();
    inference::run(
        store.clone(),
        Arc::new(provider.clone()),
        hub.clone(),
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request: pb::InferenceStreamRequest {
                messages: vec![
                    text_message(pb::InferenceMessageRole::User, "question"),
                    assistant,
                ],
                ..Default::default()
            },
        },
    )
    .await
    .unwrap();
    let requests = provider.requests();
    let ProjectedContent::Assistant { replay_state, .. } = &requests[0].history[1].content else {
        panic!("assistant projection expected");
    };
    let state = replay_state.as_ref().expect("replay state");
    assert_eq!(state.provider_kind, "openai_responses");
    assert_eq!(state.value["items"][0]["encrypted_content"], json!("enc"));
}

#[tokio::test]
async fn requested_model_parameters_set_context_reasoning_and_fast_tier() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call".into(),
        },
        ModelEvent::Done(FinishReason::Stop),
    ]);
    let hub = InferenceHub::default();
    let requested = pb::InferenceRequestedModel {
        model_id: model.model_hash.clone(),
        max_mode: true,
        parameters: vec![
            pb::InferenceModelParameterValue {
                id: "context".into(),
                value: "356000".into(),
            },
            pb::InferenceModelParameterValue {
                id: "reasoning".into(),
                value: "xhigh".into(),
            },
            pb::InferenceModelParameterValue {
                id: "fast".into(),
                value: "true".into(),
            },
        ],
        built_in_model: false,
    };
    inference::run(
        store.clone(),
        Arc::new(provider.clone()),
        hub,
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: Some(requested.clone()),
            request: pb::InferenceStreamRequest {
                messages: vec![text_message(pb::InferenceMessageRole::User, "hello")],
                ..Default::default()
            },
        },
    )
    .await
    .unwrap();
    let model_spec = &provider.requests()[0].model;
    assert_eq!(model_spec.context_window_tokens, Some(356_000));
    assert!(model_spec.reasoning.enabled);
    assert_eq!(model_spec.reasoning.effort.as_deref(), Some("xhigh"));
    assert_eq!(model_spec.latency, cursor_server::model::ModelLatency::Fast);

    let ready = inference::run_ready(
        &pb::RunInferenceRunRequest {
            conversation_id: "conversation".into(),
            requested_model: Some(requested.clone()),
            ..Default::default()
        },
        Some(&requested),
        Some(&model),
    );
    assert!(ready.supports_self_summary);
    assert!(ready.accepts_subagent_model_resolution);
    assert!(ready.accepts_aborted_finish);
    assert_eq!(
        ready
            .prompt_model_metadata
            .as_ref()
            .unwrap()
            .agent_token_limit,
        Some(356_000)
    );
    assert!(ready.summarization.is_some());
    let compression = ready.request_compression.as_ref().unwrap();
    assert_eq!(
        compression.encodings,
        vec![pb::RunInferenceRequestEncoding::Gzip as i32]
    );
    assert_eq!(compression.max_decoded_bytes, 16 * 1024 * 1024);
    assert_eq!(compression.treatment_percent, 100);
}

#[tokio::test]
async fn subagent_model_resolution_matches_configured_hashes_ids_and_names() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let models = store.models().await.unwrap();
    let hash = models[0].model_hash.clone();
    let result = inference::resolve_subagent_models(
        &pb::RunInferenceResolveSubagentModels {
            resolution_id: "resolution".into(),
            requested_models: vec![hash.clone(), "Example".into(), "missing".into()],
        },
        &models,
    );
    assert_eq!(result.resolution_id, "resolution");
    assert_eq!(result.models.len(), 3);
    assert_eq!(
        result.models[0].resolved_slug.as_deref(),
        Some(hash.as_str())
    );
    assert_eq!(
        result.models[1].resolved_slug.as_deref(),
        Some(hash.as_str())
    );
    assert_eq!(result.models[2].resolved_slug, None);
}

#[test]
fn resolve_subagent_models_frame_is_classified_as_an_inference_frame() {
    use cursor_server::cursor::protocol::inference::{decode, Frame};
    let message = pb::RunInferenceClientMessage {
        message: Some(
            pb::run_inference_client_message::Message::ResolveSubagentModels(
                pb::RunInferenceResolveSubagentModels {
                    resolution_id: "resolution".into(),
                    requested_models: vec!["model-hash".into()],
                },
            ),
        ),
    };
    let frame = decode(&message.encode_to_vec()).unwrap().unwrap();
    assert!(matches!(frame, Frame::ResolveSubagentModels(_)));
}

#[tokio::test]
async fn concurrent_tool_calls_are_serialized_for_the_client() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call".into(),
        },
        ModelEvent::ToolCallStart {
            index: 0,
            call_id: "call-a".into(),
            name: "Read".into(),
        },
        ModelEvent::ToolCallStart {
            index: 1,
            call_id: "call-b".into(),
            name: "Read".into(),
        },
        ModelEvent::ToolCallArgumentsDelta {
            index: 0,
            delta: "{\"path\":\"a.ts\"}".into(),
        },
        ModelEvent::ToolCallArgumentsDelta {
            index: 1,
            delta: "{\"path\":\"b.ts\"}".into(),
        },
        ModelEvent::ToolCallEnd { index: 0 },
        ModelEvent::ToolCallEnd { index: 1 },
        ModelEvent::Done(FinishReason::ToolUse),
    ]);
    let hub = InferenceHub::default();
    inference::run(
        store.clone(),
        Arc::new(provider.clone()),
        hub.clone(),
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request: pb::InferenceStreamRequest {
                messages: vec![text_message(
                    pb::InferenceMessageRole::User,
                    "read two files",
                )],
                tools: vec![pb::InferenceAgentTool {
                    name: "Read".into(),
                    description: "Read a file".into(),
                    parameters: json_struct(json!({
                        "type": "object",
                        "properties": {"path": {"type": "string"}}
                    })),
                    ..Default::default()
                }],
                ..Default::default()
            },
        },
    )
    .await
    .unwrap();

    let frames = server_frames(&hub).await;
    let inner = responses(&frames);
    let parts: Vec<&pb::InferenceToolCallStreamPart> = inner
        .iter()
        .filter_map(|response| match response.response.as_ref() {
            Some(pb::inference_stream_response::Response::ToolCallPart(part)) => Some(part),
            _ => None,
        })
        .collect();
    // Tool calls stay contiguous on the Cursor client: call-a starts, streams,
    // completes before call-b starts. call-b's arguments were buffered first.
    let first_a = parts
        .iter()
        .position(|part| part.tool_call_id == "call-a")
        .unwrap();
    let first_b = parts
        .iter()
        .position(|part| part.tool_call_id == "call-b")
        .unwrap();
    let last_a = parts
        .iter()
        .rposition(|part| part.tool_call_id == "call-a")
        .unwrap();
    assert!(first_a < last_a && last_a < first_b);
    let args_a: String = parts
        .iter()
        .filter(|part| part.tool_call_id == "call-a" && !part.is_complete)
        .map(|part| part.args.as_str())
        .collect();
    let args_b: String = parts
        .iter()
        .filter(|part| part.tool_call_id == "call-b" && !part.is_complete)
        .map(|part| part.args.as_str())
        .collect();
    assert_eq!(args_a, "{\"path\":\"a.ts\"}");
    assert_eq!(args_b, "{\"path\":\"b.ts\"}");
    let info = inner
        .iter()
        .find_map(|response| match response.response.as_ref() {
            Some(pb::inference_stream_response::Response::ResponseInfo(info)) => Some(info),
            _ => None,
        })
        .unwrap();
    let calls = &info.messages[0].tool_calls;
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].tool_call_id, "call-a");
    assert_eq!(calls[1].tool_call_id, "call-b");
}

#[test]
fn gzip_compressed_invoke_model_decodes_to_the_same_inference_request() {
    use flate2::{write::GzEncoder, Compression};
    use std::io::Write;
    let original = pb::InferenceStreamRequest {
        messages: vec![text_message(pb::InferenceMessageRole::User, "hello")],
        tools: vec![pb::InferenceAgentTool {
            name: "Read".into(),
            description: "Read".into(),
            parameters: json_struct(json!({"type": "object"})),
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&original.encode_to_vec()).unwrap();
    let compressed = encoder.finish().unwrap();
    let invoke = pb::RunInferenceInvokeModel {
        invocation_id: "invocation".into(),
        compressed_request: Some(pb::RunInferenceCompressedRequest {
            encoding: pb::RunInferenceRequestEncoding::Gzip as i32,
            decoded_size: original.encoded_len() as u32,
            data: compressed,
        }),
        ..Default::default()
    };
    let decoded = inference::decode_invoke_request(&invoke).unwrap().unwrap();
    assert_eq!(decoded, original);
}

#[tokio::test]
async fn context_overflow_stream_error_is_not_overridden_by_a_terminal_invocation_error() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push_error(cursor_server::Error::Provider(
        "provider error: context_length_exceeded: maximum context length exceeded".into(),
    ));
    let hub = InferenceHub::default();
    let request = pb::InferenceStreamRequest {
        messages: vec![text_message(pb::InferenceMessageRole::User, "hello")],
        ..Default::default()
    };

    let error = inference::run(
        store,
        Arc::new(provider),
        hub.clone(),
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request,
        },
    )
    .await
    .unwrap_err();
    assert!(error.to_string().contains("context_length_exceeded"));

    let frames = server_frames(&hub).await;
    let inner = responses(&frames);
    let stream_error = inner
        .iter()
        .find_map(|response| match response.response.as_ref() {
            Some(pb::inference_stream_response::Response::Error(error)) => Some(error),
            _ => None,
        })
        .expect("stream error");
    assert!(stream_error.is_input_token_limit_error);
    assert_eq!(
        stream_error.error_type,
        pb::InferenceStreamErrorType::InputTokenLimit as i32
    );
    assert_eq!(stream_error.code, "context_length_exceeded");

    let ends: Vec<_> = frames
        .iter()
        .filter_map(|frame| match frame.message.as_ref() {
            Some(pb::run_inference_server_message::Message::InvocationEnd(end)) => Some(end),
            _ => None,
        })
        .collect();
    assert_eq!(ends.len(), 1);
    assert!(
        ends[0].error.is_none(),
        "a terminal error would replace the input-token-limit stream error in Cursor's queue"
    );
}

#[test]
fn run_ready_advertises_scaled_summarization_thresholds() {
    let requested = pb::InferenceRequestedModel {
        model_id: "requested".into(),
        parameters: vec![pb::InferenceModelParameterValue {
            id: "context".into(),
            value: "12000".into(),
        }],
        ..Default::default()
    };
    let ready = inference::run_ready(
        &pb::RunInferenceRunRequest::default(),
        Some(&requested),
        None,
    );
    assert!(ready.supports_self_summary);
    assert_eq!(
        ready
            .prompt_model_metadata
            .as_ref()
            .unwrap()
            .agent_token_limit,
        Some(12000)
    );
    let summary = ready.summarization.expect("summarization config");
    assert_eq!(summary.model.unwrap().model_id, "requested");
    assert!(summary.is_fallback_to_main_model);
    assert_eq!(summary.max_prompt_chars, 33_600);
    let background = summary.background.expect("background thresholds");
    assert_eq!(background.unused_tokens_threshold_to_start, Some(10_000));
    assert_eq!(
        background.unused_percent_tokens_threshold_to_start,
        Some(0.1)
    );
    assert_eq!(background.unused_tokens_threshold_to_persist, Some(10_000));
    assert_eq!(
        background.unused_percent_tokens_threshold_to_persist,
        Some(0.1)
    );
    assert!(background.require_trigger_threshold_for_mid_loop_persist);
    assert!(background.discard_on_error);
}

#[tokio::test]
async fn image_and_text_file_content_parts_project_to_provider_content() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call".into(),
        },
        ModelEvent::Done(FinishReason::Stop),
    ]);
    let hub = InferenceHub::default();
    let content = pb::InferenceContentParts {
        parts: vec![
            pb::InferenceContentPart {
                part: Some(pb::inference_content_part::Part::Text(
                    pb::InferenceTextPart {
                        text: "describe".into(),
                        ..Default::default()
                    },
                )),
            },
            pb::InferenceContentPart {
                part: Some(pb::inference_content_part::Part::Image(
                    pb::InferenceImagePart {
                        data: "data:image/png;base64,iVBORw0KGgo=".into(),
                        mime_type: Some("image/png".into()),
                        ..Default::default()
                    },
                )),
            },
            pb::InferenceContentPart {
                part: Some(pb::inference_content_part::Part::File(
                    pb::InferenceFilePart {
                        data: "aGVsbG8=".into(),
                        media_type: "text/plain".into(),
                        filename: Some("notes.txt".into()),
                        ..Default::default()
                    },
                )),
            },
        ],
    };
    let request = pb::InferenceStreamRequest {
        messages: vec![pb::InferenceCoreMessage {
            role: pb::InferenceMessageRole::User as i32,
            content: Some(pb::inference_core_message::Content::Parts(content)),
            ..Default::default()
        }],
        ..Default::default()
    };
    inference::run(
        store,
        Arc::new(provider.clone()),
        hub,
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request,
        },
    )
    .await
    .unwrap();

    let requests = provider.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].history.len(), 1);
    let ProjectedContent::Parts(parts) = &requests[0].history[0].content else {
        panic!("user content parts expected");
    };
    assert_eq!(parts.len(), 3);
    assert!(matches!(&parts[0], ContentPart::Text { text } if text == "describe"));
    assert!(matches!(
        &parts[1],
        ContentPart::Image { mime_type, data }
            if mime_type == "image/png" && data == b"\x89PNG\r\n\x1a\n"
    ));
    assert!(matches!(
        &parts[2],
        ContentPart::Text { text } if text == "[notes.txt]\nhello"
    ));
}

#[tokio::test]
async fn bidi_run_request_publishes_ready_and_activates_the_inference_route() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    let assets = cursor_server::cursor::prompting::PromptAssets::load(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("prompt/cursor")
            .as_path(),
    )
    .unwrap();
    let registry = cursor_server::cursor::TransportRegistry::new(
        store,
        Arc::new(provider),
        cursor_server::cursor::prompting::PromptCompiler::new(assets),
    );
    let request = pb::RunInferenceRunRequest {
        conversation_id: "conversation".into(),
        requested_model: Some(pb::InferenceRequestedModel {
            model_id: model.model_hash.clone(),
            parameters: vec![pb::InferenceModelParameterValue {
                id: "context".into(),
                value: "12000".into(),
            }],
            ..Default::default()
        }),
        agent_mode: Some("agent".into()),
        turn_agent_mode: Some("agent".into()),
        ..Default::default()
    };
    cursor_server::api::cursor::bidi::handle_inference(
        &registry,
        "request",
        cursor_server::cursor::protocol::inference::Frame::RunRequest(Box::new(request)),
    )
    .await
    .unwrap();
    assert!(registry.inference().is_active("request").await);
    let (queued, _receiver) = registry.inference().subscribe("request").await;
    let frames: Vec<pb::RunInferenceServerMessage> = queued
        .iter()
        .map(|bytes| pb::RunInferenceServerMessage::decode(&bytes[5..]).unwrap())
        .collect();
    let ready = frames
        .iter()
        .find_map(|frame| match &frame.message {
            Some(pb::run_inference_server_message::Message::RunReady(ready)) => Some(ready),
            _ => None,
        })
        .expect("run_ready frame");
    assert!(ready.supports_self_summary);
    assert!(ready.accepts_aborted_finish);
    assert!(ready.summarization.is_some());
    assert_eq!(
        ready
            .resolved_model
            .as_ref()
            .expect("resolved_model")
            .model_id,
        model.model_hash
    );
    assert_eq!(
        ready
            .prompt_model_metadata
            .as_ref()
            .unwrap()
            .agent_token_limit,
        Some(12000)
    );
}

#[tokio::test]
async fn empty_provider_completion_omits_response_info() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call".into(),
        },
        ModelEvent::Done(FinishReason::Stop),
    ]);
    let hub = InferenceHub::default();
    let request = pb::InferenceStreamRequest {
        messages: vec![text_message(pb::InferenceMessageRole::User, "hello")],
        ..Default::default()
    };
    inference::run(
        store,
        Arc::new(provider),
        hub.clone(),
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request,
        },
    )
    .await
    .unwrap();

    let frames = server_frames(&hub).await;
    let inner = responses(&frames);
    assert!(
        inner.iter().all(|response| !matches!(
            response.response.as_ref(),
            Some(pb::inference_stream_response::Response::ResponseInfo(_))
        )),
        "an empty completion must not emit an empty response_info"
    );
    assert!(frames.iter().any(|frame| matches!(
        frame.message.as_ref(),
        Some(pb::run_inference_server_message::Message::InvocationEnd(_))
    )));
}

#[tokio::test]
async fn generic_provider_error_is_not_classified_as_input_token_limit_and_has_no_terminal_error() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push_error(cursor_server::Error::Provider(
        "429 Too Many Requests".into(),
    ));
    let hub = InferenceHub::default();
    let request = pb::InferenceStreamRequest {
        messages: vec![text_message(pb::InferenceMessageRole::User, "hello")],
        ..Default::default()
    };
    inference::run(
        store,
        Arc::new(provider),
        hub.clone(),
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request,
        },
    )
    .await
    .unwrap_err();

    let frames = server_frames(&hub).await;
    let inner = responses(&frames);
    let stream_error = inner
        .iter()
        .find_map(|response| match response.response.as_ref() {
            Some(pb::inference_stream_response::Response::Error(error)) => Some(error),
            _ => None,
        })
        .expect("stream error");
    assert!(!stream_error.is_input_token_limit_error);
    assert_eq!(stream_error.error_type, 0);
    assert_eq!(stream_error.code, "");
    let ends: Vec<_> = frames
        .iter()
        .filter_map(|frame| match frame.message.as_ref() {
            Some(pb::run_inference_server_message::Message::InvocationEnd(end)) => Some(end),
            _ => None,
        })
        .collect();
    assert_eq!(ends.len(), 1);
    assert!(ends[0].error.is_none());
}

#[tokio::test]
async fn gzip_compressed_invoke_model_runs_through_the_bidi_handler_to_completion() {
    use flate2::{write::GzEncoder, Compression};
    use std::io::Write;

    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call".into(),
        },
        ModelEvent::TextStart,
        ModelEvent::TextDelta("gzip ok".into()),
        ModelEvent::TextEnd,
        ModelEvent::Done(FinishReason::Stop),
    ]);
    let assets = cursor_server::cursor::prompting::PromptAssets::load(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("prompt/cursor")
            .as_path(),
    )
    .unwrap();
    let registry = cursor_server::cursor::TransportRegistry::new(
        store,
        Arc::new(provider),
        cursor_server::cursor::prompting::PromptCompiler::new(assets),
    );
    let run = pb::RunInferenceRunRequest {
        conversation_id: "conversation".into(),
        requested_model: Some(pb::InferenceRequestedModel {
            model_id: model.model_hash.clone(),
            ..Default::default()
        }),
        agent_mode: Some("agent".into()),
        turn_agent_mode: Some("agent".into()),
        ..Default::default()
    };
    cursor_server::api::cursor::bidi::handle_inference(
        &registry,
        "request",
        cursor_server::cursor::protocol::inference::Frame::RunRequest(Box::new(run)),
    )
    .await
    .unwrap();

    let original = pb::InferenceStreamRequest {
        messages: vec![text_message(pb::InferenceMessageRole::User, "hello")],
        ..Default::default()
    };
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&original.encode_to_vec()).unwrap();
    let compressed = encoder.finish().unwrap();
    let invoke = pb::RunInferenceInvokeModel {
        invocation_id: "invocation".into(),
        compressed_request: Some(pb::RunInferenceCompressedRequest {
            encoding: pb::RunInferenceRequestEncoding::Gzip as i32,
            decoded_size: original.encoded_len() as u32,
            data: compressed,
        }),
        ..Default::default()
    };
    let (queued, mut receiver) = registry.inference().subscribe("request").await;
    assert!(!queued.is_empty(), "run_ready is queued first");
    cursor_server::api::cursor::bidi::handle_inference(
        &registry,
        "request",
        cursor_server::cursor::protocol::inference::Frame::InvokeModel(Box::new(invoke)),
    )
    .await
    .unwrap();

    let mut text = String::new();
    let mut saw_end = false;
    while !saw_end {
        let bytes = tokio::time::timeout(std::time::Duration::from_secs(3), receiver.recv())
            .await
            .expect("invocation frame timeout")
            .expect("invocation receiver closed");
        let frame = pb::RunInferenceServerMessage::decode(&bytes[5..]).unwrap();
        match frame.message {
            Some(pb::run_inference_server_message::Message::InvocationResponse(response)) => {
                if let Some(pb::inference_stream_response::Response::TextPart(part)) =
                    response.response.and_then(|response| response.response)
                {
                    if !part.is_final {
                        text.push_str(&part.text);
                    }
                }
            }
            Some(pb::run_inference_server_message::Message::InvocationEnd(end)) => {
                assert_eq!(end.invocation_id, "invocation");
                assert!(end.error.is_none());
                saw_end = true;
            }
            _ => {}
        }
    }
    assert_eq!(text, "gzip ok");
    assert!(registry.inference().is_active("request").await);
}

#[tokio::test]
async fn partial_text_before_provider_error_is_streamed_without_response_info() {
    use cursor_server::provider::ModelEvent::*;

    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push_results(vec![
        Ok(Start {
            model_call_id: "provider-call".into(),
        }),
        Ok(TextStart),
        Ok(TextDelta("partial".into())),
        Err(cursor_server::Error::Provider(
            "connection reset by peer".into(),
        )),
    ]);
    let hub = InferenceHub::default();
    let request = pb::InferenceStreamRequest {
        messages: vec![text_message(pb::InferenceMessageRole::User, "hello")],
        ..Default::default()
    };
    inference::run(
        store,
        Arc::new(provider),
        hub.clone(),
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request,
        },
    )
    .await
    .unwrap_err();

    let frames = server_frames(&hub).await;
    let inner = responses(&frames);
    let text: String = inner
        .iter()
        .filter_map(|response| match response.response.as_ref() {
            Some(pb::inference_stream_response::Response::TextPart(part)) if !part.is_final => {
                Some(part.text.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(text, "partial");
    assert!(inner.iter().any(|response| matches!(
        response.response.as_ref(),
        Some(pb::inference_stream_response::Response::Error(_))
    )));
    assert!(inner.iter().all(|response| !matches!(
        response.response.as_ref(),
        Some(pb::inference_stream_response::Response::ResponseInfo(_))
    )));
    assert!(matches!(
        frames.last().and_then(|frame| frame.message.as_ref()),
        Some(pb::run_inference_server_message::Message::InvocationEnd(end)) if end.error.is_none()
    ));
}

#[tokio::test]
async fn malformed_tool_arguments_are_preserved_as_raw_args_for_client_validation() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let malformed = "{\"command\":";
    let provider = fake_provider::FakeProvider::default();
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call".into(),
        },
        ModelEvent::ToolCallStart {
            index: 0,
            call_id: "call-1".into(),
            name: "Shell".into(),
        },
        ModelEvent::ToolCallArgumentsDelta {
            index: 0,
            delta: malformed.into(),
        },
        ModelEvent::ToolCallEnd { index: 0 },
        ModelEvent::Done(FinishReason::ToolUse),
    ]);
    let hub = InferenceHub::default();
    let request = pb::InferenceStreamRequest {
        messages: vec![text_message(pb::InferenceMessageRole::User, "hello")],
        ..Default::default()
    };
    inference::run(
        store,
        Arc::new(provider),
        hub.clone(),
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request,
        },
    )
    .await
    .unwrap();

    let frames = server_frames(&hub).await;
    let inner = responses(&frames);
    assert!(inner.iter().any(|response| matches!(
        response.response.as_ref(),
        Some(pb::inference_stream_response::Response::ToolCallPart(part))
            if part.is_complete && part.args == malformed
    )));
    let info = inner
        .iter()
        .find_map(|response| match response.response.as_ref() {
            Some(pb::inference_stream_response::Response::ResponseInfo(info)) => Some(info),
            _ => None,
        })
        .expect("response_info");
    let call = &info.messages[0].tool_calls[0];
    assert!(call.args.is_none());
    assert_eq!(call.raw_tool_call_args.as_deref(), Some(malformed));
}

#[tokio::test]
async fn cancelling_midstream_finishes_without_response_info_or_terminal_error() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push_suspending(vec![
        ModelEvent::Start {
            model_call_id: "provider-call".into(),
        },
        ModelEvent::TextStart,
        ModelEvent::TextDelta("partial".into()),
    ]);
    let hub = InferenceHub::default();
    let request = pb::InferenceStreamRequest {
        messages: vec![text_message(pb::InferenceMessageRole::User, "hello")],
        ..Default::default()
    };
    let (queued, mut receiver) = hub.subscribe("request").await;
    assert!(queued.is_empty());
    let task = tokio::spawn(inference::run(
        store,
        Arc::new(provider),
        hub.clone(),
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request,
        },
    ));

    let mut saw_partial = false;
    while !saw_partial {
        let bytes = tokio::time::timeout(std::time::Duration::from_secs(2), receiver.recv())
            .await
            .expect("partial text timeout")
            .expect("receiver closed");
        let frame = pb::RunInferenceServerMessage::decode(&bytes[5..]).unwrap();
        if let Some(pb::run_inference_server_message::Message::InvocationResponse(response)) =
            frame.message
        {
            if let Some(pb::inference_stream_response::Response::TextPart(part)) =
                response.response.and_then(|response| response.response)
            {
                if !part.is_final && part.text == "partial" {
                    saw_partial = true;
                }
            }
        }
    }

    hub.cancel_invocation("request", "invocation").await;
    let outcome = tokio::time::timeout(std::time::Duration::from_secs(2), task)
        .await
        .expect("inference task did not cancel promptly")
        .expect("inference task panicked");
    assert!(outcome.is_ok());

    let mut later = Vec::new();
    while let Ok(bytes) = receiver.try_recv() {
        later.push(pb::RunInferenceServerMessage::decode(&bytes[5..]).unwrap());
    }
    let responses: Vec<_> = later
        .iter()
        .filter_map(|frame| match frame.message.as_ref() {
            Some(pb::run_inference_server_message::Message::InvocationResponse(response)) => {
                response.response.as_ref()
            }
            _ => None,
        })
        .collect();
    assert!(responses.iter().all(|response| !matches!(
        response.response.as_ref(),
        Some(pb::inference_stream_response::Response::ResponseInfo(_))
    )));
    assert!(later.iter().all(|frame| !matches!(
        frame.message.as_ref(),
        Some(pb::run_inference_server_message::Message::InvocationEnd(_))
    )));
}

#[tokio::test]
async fn two_invocation_tool_loop_round_trips_the_tool_result_and_final_text() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call-1".into(),
        },
        ModelEvent::ToolCallStart {
            index: 0,
            call_id: "call-1".into(),
            name: "Shell".into(),
        },
        ModelEvent::ToolCallArgumentsDelta {
            index: 0,
            delta: "{\"command\":\"echo hi\"}".into(),
        },
        ModelEvent::ToolCallEnd { index: 0 },
        ModelEvent::Done(FinishReason::ToolUse),
    ]);
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call-2".into(),
        },
        ModelEvent::TextStart,
        ModelEvent::TextDelta("final answer".into()),
        ModelEvent::TextEnd,
        ModelEvent::Done(FinishReason::Stop),
    ]);
    let hub = InferenceHub::default();
    let first_messages = vec![
        text_message(pb::InferenceMessageRole::System, "system"),
        text_message(pb::InferenceMessageRole::User, "run echo hi"),
    ];
    inference::run(
        store.clone(),
        Arc::new(provider.clone()),
        hub.clone(),
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation-1".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request: pb::InferenceStreamRequest {
                messages: first_messages.clone(),
                ..Default::default()
            },
        },
    )
    .await
    .unwrap();

    let assistant = pb::InferenceCoreMessage {
        role: pb::InferenceMessageRole::Assistant as i32,
        tool_calls: vec![pb::InferenceToolCall {
            tool_call_id: "call-1".into(),
            tool_name: "Shell".into(),
            args: json_struct(json!({"command": "echo hi"})),
            raw_tool_call_args: None,
        }],
        ..Default::default()
    };
    let tool = pb::InferenceCoreMessage {
        role: pb::InferenceMessageRole::Tool as i32,
        content: Some(pb::inference_core_message::Content::ToolContent(
            pb::InferenceToolResultContent {
                parts: vec![pb::InferenceToolResultPart {
                    tool_call_id: "call-1".into(),
                    tool_name: "Shell".into(),
                    result: Some(prost_value(&json!("hi\n"))),
                    is_error: false,
                    experimental_content: Vec::new(),
                    provider_options: None,
                    cursor_tool_call_is_error: None,
                }],
            },
        )),
        ..Default::default()
    };
    let mut second_messages = first_messages;
    second_messages.push(assistant);
    second_messages.push(tool);
    inference::run(
        store,
        Arc::new(provider.clone()),
        hub.clone(),
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation-2".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request: pb::InferenceStreamRequest {
                messages: second_messages,
                ..Default::default()
            },
        },
    )
    .await
    .unwrap();

    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    let ProjectedContent::ToolResult(result) = &requests[1].history[2].content else {
        panic!("second invocation must see the tool result");
    };
    assert_eq!(result.call_id, "call-1");
    assert_eq!(result.content, "hi\n");
    assert!(!result.is_error);

    let frames = server_frames(&hub).await;
    let inner = responses(&frames);
    assert!(inner.iter().any(|response| matches!(
        response.response.as_ref(),
        Some(pb::inference_stream_response::Response::ToolCallPart(part))
            if part.is_complete && part.tool_name == "Shell" && part.args.contains("echo hi")
    )));
    assert!(inner.iter().any(|response| matches!(
        response.response.as_ref(),
        Some(pb::inference_stream_response::Response::TextPart(part))
            if !part.is_final && part.text == "final answer"
    )));
    let ends = frames
        .iter()
        .filter_map(|frame| match frame.message.as_ref() {
            Some(pb::run_inference_server_message::Message::InvocationEnd(end)) => Some(end),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(ends.len(), 2);
    assert!(ends.iter().all(|end| end.error.is_none()));
}

#[tokio::test]
async fn tool_error_result_projects_is_error_into_the_provider_history() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call".into(),
        },
        ModelEvent::Done(FinishReason::Stop),
    ]);
    let hub = InferenceHub::default();
    let request = pb::InferenceStreamRequest {
        messages: vec![
            text_message(pb::InferenceMessageRole::User, "run it"),
            pb::InferenceCoreMessage {
                role: pb::InferenceMessageRole::Assistant as i32,
                tool_calls: vec![pb::InferenceToolCall {
                    tool_call_id: "call-1".into(),
                    tool_name: "Shell".into(),
                    args: json_struct(json!({"command": "false"})),
                    raw_tool_call_args: None,
                }],
                ..Default::default()
            },
            pb::InferenceCoreMessage {
                role: pb::InferenceMessageRole::Tool as i32,
                content: Some(pb::inference_core_message::Content::ToolContent(
                    pb::InferenceToolResultContent {
                        parts: vec![pb::InferenceToolResultPart {
                            tool_call_id: "call-1".into(),
                            tool_name: "Shell".into(),
                            result: Some(prost_value(&json!("exit code 7"))),
                            is_error: true,
                            experimental_content: Vec::new(),
                            provider_options: None,
                            cursor_tool_call_is_error: None,
                        }],
                    },
                )),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    inference::run(
        store,
        Arc::new(provider.clone()),
        hub,
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request,
        },
    )
    .await
    .unwrap();

    let requests = provider.requests();
    let ProjectedContent::ToolResult(result) = &requests[0].history[2].content else {
        panic!("tool result projection expected");
    };
    assert!(result.is_error);
    assert_eq!(result.content, "exit code 7");
}

#[tokio::test]
async fn thinking_events_stream_thinking_and_populate_response_info_reasoning() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call".into(),
        },
        ModelEvent::ThinkingStart,
        ModelEvent::ThinkingDelta("thought".into()),
        ModelEvent::ThinkingEnd,
        ModelEvent::TextStart,
        ModelEvent::TextDelta("answer".into()),
        ModelEvent::TextEnd,
        ModelEvent::Done(FinishReason::Stop),
    ]);
    let hub = InferenceHub::default();
    inference::run(
        store,
        Arc::new(provider),
        hub.clone(),
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request: pb::InferenceStreamRequest {
                messages: vec![text_message(pb::InferenceMessageRole::User, "hello")],
                ..Default::default()
            },
        },
    )
    .await
    .unwrap();

    let frames = server_frames(&hub).await;
    let inner = responses(&frames);
    let thinking: String = inner
        .iter()
        .filter_map(|response| match response.response.as_ref() {
            Some(pb::inference_stream_response::Response::ThinkingPart(part)) => {
                Some(part.text.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(thinking, "thought");
    let text: String = inner
        .iter()
        .filter_map(|response| match response.response.as_ref() {
            Some(pb::inference_stream_response::Response::TextPart(part)) if !part.is_final => {
                Some(part.text.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(text, "answer");
    let info = inner
        .iter()
        .find_map(|response| match response.response.as_ref() {
            Some(pb::inference_stream_response::Response::ResponseInfo(info)) => Some(info),
            _ => None,
        })
        .expect("response_info");
    let message = &info.messages[0];
    assert_eq!(message.reasoning_parts.len(), 1);
    assert_eq!(message.reasoning_parts[0].text, "thought");
}

#[tokio::test]
async fn provider_stream_without_done_is_an_error_after_partial_output() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call".into(),
        },
        ModelEvent::TextStart,
        ModelEvent::TextDelta("partial".into()),
    ]);
    let hub = InferenceHub::default();
    let error = inference::run(
        store,
        Arc::new(provider),
        hub.clone(),
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request: pb::InferenceStreamRequest {
                messages: vec![text_message(pb::InferenceMessageRole::User, "hello")],
                ..Default::default()
            },
        },
    )
    .await
    .unwrap_err();
    assert!(error.to_string().contains("without Done"), "{error}");

    let frames = server_frames(&hub).await;
    let inner = responses(&frames);
    assert!(inner.iter().any(|response| matches!(
        response.response.as_ref(),
        Some(pb::inference_stream_response::Response::TextPart(part)) if part.text == "partial"
    )));
    assert!(inner.iter().all(|response| !matches!(
        response.response.as_ref(),
        Some(pb::inference_stream_response::Response::ResponseInfo(_))
    )));
}

#[tokio::test]
async fn requested_model_boolean_thinking_fast_false_and_unknown_parameters_are_applied() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    let hub = InferenceHub::default();
    let parameter = |id: &str, value: &str| pb::InferenceModelParameterValue {
        id: id.into(),
        value: value.into(),
    };
    let cases = [
        (
            vec![parameter("thinking", "true")],
            true,
            None,
            cursor_server::model::ModelLatency::Standard,
        ),
        (
            vec![
                parameter("reasoning", "xhigh"),
                parameter("thinking", "false"),
                parameter("fast", "false"),
                parameter("unknown_parameter", "ignored"),
            ],
            false,
            Some("xhigh"),
            cursor_server::model::ModelLatency::Standard,
        ),
        (
            vec![parameter("reasoning", "off")],
            false,
            None,
            cursor_server::model::ModelLatency::Standard,
        ),
    ];
    for (index, (parameters, enabled, effort, latency)) in cases.into_iter().enumerate() {
        provider.push(vec![
            ModelEvent::Start {
                model_call_id: format!("provider-call-{index}"),
            },
            ModelEvent::Done(FinishReason::Stop),
        ]);
        inference::run(
            store.clone(),
            Arc::new(provider.clone()),
            hub.clone(),
            Invocation {
                request_id: "request".into(),
                invocation_id: format!("invocation-{index}"),
                conversation_id: "conversation".into(),
                resolved_model: Some(model.model_hash.clone()),
                requested_model: Some(pb::InferenceRequestedModel {
                    model_id: model.model_hash.clone(),
                    parameters,
                    ..Default::default()
                }),
                request: pb::InferenceStreamRequest {
                    messages: vec![text_message(pb::InferenceMessageRole::User, "hello")],
                    ..Default::default()
                },
            },
        )
        .await
        .unwrap();
        let spec = &provider.requests()[index].model;
        assert_eq!(spec.reasoning.enabled, enabled, "case {index}");
        assert_eq!(spec.reasoning.effort.as_deref(), effort, "case {index}");
        assert_eq!(spec.latency, latency, "case {index}");
    }

    for (id, value, expected) in [
        (
            "context",
            "not-a-number",
            "invalid Cursor context token count",
        ),
        (
            "thinking",
            "maybe",
            "invalid Cursor boolean model parameter",
        ),
    ] {
        let error = inference::run(
            store.clone(),
            Arc::new(provider.clone()),
            hub.clone(),
            Invocation {
                request_id: "request".into(),
                invocation_id: format!("bad-{id}"),
                conversation_id: "conversation".into(),
                resolved_model: Some(model.model_hash.clone()),
                requested_model: Some(pb::InferenceRequestedModel {
                    model_id: model.model_hash.clone(),
                    parameters: vec![parameter(id, value)],
                    ..Default::default()
                }),
                request: pb::InferenceStreamRequest {
                    messages: vec![text_message(pb::InferenceMessageRole::User, "hello")],
                    ..Default::default()
                },
            },
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
    }
    assert_eq!(
        provider.requests().len(),
        3,
        "invalid parameters must not reach the provider"
    );
}

#[tokio::test]
async fn invalid_provider_tool_event_sequences_are_protocol_errors() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call".into(),
        },
        ModelEvent::ToolCallArgumentsDelta {
            index: 0,
            delta: "{}".into(),
        },
    ]);
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call".into(),
        },
        ModelEvent::ToolCallEnd { index: 0 },
    ]);
    let hub = InferenceHub::default();
    for (index, expected) in [
        "provider emitted tool arguments without an open tool",
        "provider ended a tool call that is not open",
    ]
    .into_iter()
    .enumerate()
    {
        let error = inference::run(
            store.clone(),
            Arc::new(provider.clone()),
            hub.clone(),
            Invocation {
                request_id: "request".into(),
                invocation_id: format!("invalid-{index}"),
                conversation_id: "conversation".into(),
                resolved_model: Some(model.model_hash.clone()),
                requested_model: None,
                request: pb::InferenceStreamRequest {
                    messages: vec![text_message(pb::InferenceMessageRole::User, "hello")],
                    ..Default::default()
                },
            },
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
    }
}

#[test]
fn decode_invoke_request_rejects_invalid_compression_variants() {
    let empty = pb::RunInferenceInvokeModel {
        invocation_id: "invocation".into(),
        ..Default::default()
    };
    assert!(inference::decode_invoke_request(&empty).unwrap().is_none());

    let plain = pb::InferenceStreamRequest {
        messages: vec![text_message(pb::InferenceMessageRole::User, "hello")],
        ..Default::default()
    };
    let uncompressed = pb::RunInferenceInvokeModel {
        invocation_id: "invocation".into(),
        request: Some(plain.clone()),
        ..Default::default()
    };
    assert_eq!(
        inference::decode_invoke_request(&uncompressed).unwrap(),
        Some(plain)
    );

    let compressed = |encoding, decoded_size, data: &[u8]| pb::RunInferenceInvokeModel {
        invocation_id: "invocation".into(),
        compressed_request: Some(pb::RunInferenceCompressedRequest {
            encoding,
            decoded_size,
            data: data.to_vec(),
        }),
        ..Default::default()
    };
    for (invoke, expected) in [
        (compressed(0, 0, &[]), "has no encoding"),
        (
            compressed(pb::RunInferenceRequestEncoding::Zstd as i32, 0, &[]),
            "zstd inference request compression is not supported",
        ),
        (
            compressed(
                pb::RunInferenceRequestEncoding::Gzip as i32,
                16 * 1024 * 1024 + 1,
                &[],
            ),
            "compressed inference request is too large",
        ),
        (
            compressed(
                pb::RunInferenceRequestEncoding::Gzip as i32,
                10,
                b"not gzip",
            ),
            "invalid gzip inference request",
        ),
    ] {
        let error = inference::decode_invoke_request(&invoke).unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
    }
}

#[tokio::test]
async fn assistant_tool_call_raw_args_fallback_and_validation_errors() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    let hub = InferenceHub::default();
    let raw_call = |raw: Option<&str>| pb::InferenceCoreMessage {
        role: pb::InferenceMessageRole::Assistant as i32,
        tool_calls: vec![pb::InferenceToolCall {
            tool_call_id: "call-1".into(),
            tool_name: "Read".into(),
            args: None,
            raw_tool_call_args: raw.map(str::to_string),
        }],
        ..Default::default()
    };
    let request_with = |assistant: pb::InferenceCoreMessage| pb::InferenceStreamRequest {
        messages: vec![
            text_message(pb::InferenceMessageRole::User, "question"),
            assistant,
        ],
        ..Default::default()
    };

    for (index, raw) in [Some("{\"path\":\"a.ts\"}"), Some("   ")]
        .into_iter()
        .enumerate()
    {
        provider.push(vec![
            ModelEvent::Start {
                model_call_id: format!("provider-call-{index}"),
            },
            ModelEvent::Done(FinishReason::Stop),
        ]);
        inference::run(
            store.clone(),
            Arc::new(provider.clone()),
            hub.clone(),
            Invocation {
                request_id: "request".into(),
                invocation_id: format!("invocation-{index}"),
                conversation_id: "conversation".into(),
                resolved_model: Some(model.model_hash.clone()),
                requested_model: None,
                request: request_with(raw_call(raw)),
            },
        )
        .await
        .unwrap();
        let ProjectedContent::Assistant { calls, .. } =
            &provider.requests()[index].history[1].content
        else {
            panic!("assistant projection expected");
        };
        let expected = if index == 0 {
            json!({"path": "a.ts"})
        } else {
            json!({})
        };
        assert_eq!(calls[0].arguments, expected);
    }

    for (raw, expected) in [
        ("{bad", "inference tool call args are not valid JSON"),
        ("[1,2]", "inference tool call args must be a JSON object"),
    ] {
        let error = inference::run(
            store.clone(),
            Arc::new(provider.clone()),
            hub.clone(),
            Invocation {
                request_id: "request".into(),
                invocation_id: format!("bad-{raw}"),
                conversation_id: "conversation".into(),
                resolved_model: Some(model.model_hash.clone()),
                requested_model: None,
                request: request_with(raw_call(Some(raw))),
            },
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
    }
    assert_eq!(provider.requests().len(), 2);
}

#[test]
fn decode_invoke_request_rejects_oversized_gzip_output_and_invalid_protobuf() {
    use flate2::{write::GzEncoder, Compression};
    use std::io::Write;

    let gzip = |data: &[u8]| {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(data).unwrap();
        encoder.finish().unwrap()
    };
    let oversized = pb::RunInferenceInvokeModel {
        invocation_id: "invocation".into(),
        compressed_request: Some(pb::RunInferenceCompressedRequest {
            encoding: pb::RunInferenceRequestEncoding::Gzip as i32,
            decoded_size: 0,
            data: gzip(&vec![b'a'; 16 * 1024 * 1024 + 1]),
        }),
        ..Default::default()
    };
    let error = inference::decode_invoke_request(&oversized).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("compressed inference request is too large"),
        "{error}"
    );

    let invalid_protobuf = pb::RunInferenceInvokeModel {
        invocation_id: "invocation".into(),
        compressed_request: Some(pb::RunInferenceCompressedRequest {
            encoding: pb::RunInferenceRequestEncoding::Gzip as i32,
            decoded_size: 4,
            data: gzip(b"junk"),
        }),
        ..Default::default()
    };
    let error = inference::decode_invoke_request(&invalid_protobuf).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("invalid compressed inference request"),
        "{error}"
    );
}

#[tokio::test]
async fn content_parts_cover_file_images_default_mime_non_utf8_and_none() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call".into(),
        },
        ModelEvent::Done(FinishReason::Stop),
    ]);
    let hub = InferenceHub::default();
    let parts = pb::InferenceContentParts {
        parts: vec![
            pb::InferenceContentPart {
                part: Some(pb::inference_content_part::Part::File(
                    pb::InferenceFilePart {
                        data: "iVBORw0KGgo=".into(),
                        media_type: "image/png".into(),
                        filename: None,
                        ..Default::default()
                    },
                )),
            },
            pb::InferenceContentPart {
                part: Some(pb::inference_content_part::Part::Image(
                    pb::InferenceImagePart {
                        data: "iVBORw0KGgo=".into(),
                        mime_type: None,
                        ..Default::default()
                    },
                )),
            },
            pb::InferenceContentPart { part: None },
        ],
    };
    inference::run(
        store.clone(),
        Arc::new(provider.clone()),
        hub.clone(),
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request: pb::InferenceStreamRequest {
                messages: vec![pb::InferenceCoreMessage {
                    role: pb::InferenceMessageRole::User as i32,
                    content: Some(pb::inference_core_message::Content::Parts(parts)),
                    ..Default::default()
                }],
                ..Default::default()
            },
        },
    )
    .await
    .unwrap();

    let ProjectedContent::Parts(parts) = &provider.requests()[0].history[0].content else {
        panic!("content parts expected");
    };
    assert_eq!(parts.len(), 2);
    assert!(matches!(
        &parts[0],
        ContentPart::Image { mime_type, data } if mime_type == "image/png" && data == b"\x89PNG\r\n\x1a\n"
    ));
    assert!(matches!(
        &parts[1],
        ContentPart::Image { mime_type, data } if mime_type == "image/png" && data == b"\x89PNG\r\n\x1a\n"
    ));

    let invalid = pb::InferenceContentParts {
        parts: vec![pb::InferenceContentPart {
            part: Some(pb::inference_content_part::Part::File(
                pb::InferenceFilePart {
                    data: "//8=".into(),
                    media_type: "text/plain".into(),
                    filename: Some("bad.txt".into()),
                    ..Default::default()
                },
            )),
        }],
    };
    let error = inference::run(
        store,
        Arc::new(provider),
        hub,
        Invocation {
            request_id: "request".into(),
            invocation_id: "invalid-file".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request: pb::InferenceStreamRequest {
                messages: vec![pb::InferenceCoreMessage {
                    role: pb::InferenceMessageRole::User as i32,
                    content: Some(pb::inference_core_message::Content::Parts(invalid)),
                    ..Default::default()
                }],
                ..Default::default()
            },
        },
    )
    .await
    .unwrap_err();
    assert!(
        error.to_string().contains("inference file is not UTF-8"),
        "{error}"
    );
}

#[tokio::test]
async fn out_of_order_tool_call_end_queues_inactive_completion_until_active_finishes() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call".into(),
        },
        ModelEvent::ToolCallStart {
            index: 0,
            call_id: "call-a".into(),
            name: "Read".into(),
        },
        ModelEvent::ToolCallStart {
            index: 1,
            call_id: "call-b".into(),
            name: "Read".into(),
        },
        ModelEvent::ToolCallArgumentsDelta {
            index: 0,
            delta: "{\"path\":\"a.ts\"}".into(),
        },
        ModelEvent::ToolCallArgumentsDelta {
            index: 1,
            delta: "{\"path\":\"b.ts\"}".into(),
        },
        ModelEvent::ToolCallEnd { index: 1 },
        ModelEvent::ToolCallEnd { index: 0 },
        ModelEvent::Done(FinishReason::ToolUse),
    ]);
    let hub = InferenceHub::default();
    inference::run(
        store,
        Arc::new(provider),
        hub.clone(),
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request: pb::InferenceStreamRequest {
                messages: vec![text_message(pb::InferenceMessageRole::User, "hello")],
                ..Default::default()
            },
        },
    )
    .await
    .unwrap();

    let frames = server_frames(&hub).await;
    let inner = responses(&frames);
    let complete: Vec<_> = inner
        .iter()
        .filter_map(|response| match response.response.as_ref() {
            Some(pb::inference_stream_response::Response::ToolCallPart(part))
                if part.is_complete =>
            {
                Some(part.tool_call_id.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(complete, vec!["call-a", "call-b"]);
}

#[tokio::test]
async fn provider_replay_state_populates_response_info_reasoning_parts() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let cases = [
        (
            "anthropic",
            json!({"blocks": [
                {"type": "thinking", "thinking": "anthropic thought", "signature": "sig"},
                {"type": "redacted_thinking", "data": "encrypted"},
                {"type": "skipped"}
            ]}),
            vec!["anthropic thought", ""],
        ),
        (
            "openai_responses",
            json!({"items": [
                {"type": "reasoning", "summary": [{"text": "sum"}], "content": [{"text": "content"}]}
            ]}),
            vec!["sumcontent"],
        ),
        (
            "openai_chat",
            json!({"reasoning_content": "chat thought"}),
            vec!["chat thought"],
        ),
    ];
    for (index, (provider_kind, value, expected)) in cases.into_iter().enumerate() {
        let provider = fake_provider::FakeProvider::default();
        provider.push(vec![
            ModelEvent::Start {
                model_call_id: format!("provider-call-{index}"),
            },
            ModelEvent::ProviderReplayState(ProviderReplayState {
                provider_kind: provider_kind.into(),
                value,
            }),
            ModelEvent::TextStart,
            ModelEvent::TextDelta("answer".into()),
            ModelEvent::TextEnd,
            ModelEvent::Done(FinishReason::Stop),
        ]);
        let hub = InferenceHub::default();
        inference::run(
            store.clone(),
            Arc::new(provider),
            hub.clone(),
            Invocation {
                request_id: "request".into(),
                invocation_id: format!("invocation-{index}"),
                conversation_id: "conversation".into(),
                resolved_model: Some(model.model_hash.clone()),
                requested_model: None,
                request: pb::InferenceStreamRequest {
                    messages: vec![text_message(pb::InferenceMessageRole::User, "hello")],
                    ..Default::default()
                },
            },
        )
        .await
        .unwrap();
        let frames = server_frames(&hub).await;
        let inner = responses(&frames);
        let info = inner
            .iter()
            .find_map(|response| match response.response.as_ref() {
                Some(pb::inference_stream_response::Response::ResponseInfo(info)) => Some(info),
                _ => None,
            })
            .expect("response_info");
        let reasoning = &info.messages[0].reasoning_parts;
        let actual: Vec<&str> = reasoning.iter().map(|part| part.text.as_str()).collect();
        assert_eq!(actual, expected, "{provider_kind}");
        if provider_kind == "anthropic" {
            assert_eq!(reasoning[0].signature.as_deref(), Some("sig"));
            assert!(reasoning[1].is_redacted);
            assert_eq!(reasoning[1].redacted_data.as_deref(), Some("encrypted"));
        }
    }
}

#[tokio::test]
async fn message_content_fallbacks_and_tool_schema_variants_project_correctly() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call".into(),
        },
        ModelEvent::Done(FinishReason::Stop),
    ]);
    let hub = InferenceHub::default();
    let system_parts = pb::InferenceCoreMessage {
        role: pb::InferenceMessageRole::System as i32,
        content: Some(pb::inference_core_message::Content::Parts(
            pb::InferenceContentParts {
                parts: vec![
                    pb::InferenceContentPart {
                        part: Some(pb::inference_content_part::Part::Text(
                            pb::InferenceTextPart {
                                text: "sys".into(),
                                ..Default::default()
                            },
                        )),
                    },
                    pb::InferenceContentPart {
                        part: Some(pb::inference_content_part::Part::Text(
                            pb::InferenceTextPart {
                                text: "1".into(),
                                ..Default::default()
                            },
                        )),
                    },
                ],
            },
        )),
        ..Default::default()
    };
    let user_fallback = pb::InferenceCoreMessage {
        role: pb::InferenceMessageRole::User as i32,
        assistant_text_parts: vec!["user ".into(), "part".into()],
        ..Default::default()
    };
    let tool_text_without_content = pb::InferenceCoreMessage {
        role: pb::InferenceMessageRole::Tool as i32,
        content: Some(pb::inference_core_message::Content::Text(
            "tool note".into(),
        )),
        ..Default::default()
    };
    let tool_results = pb::InferenceCoreMessage {
        role: pb::InferenceMessageRole::Tool as i32,
        content: Some(pb::inference_core_message::Content::ToolContent(
            pb::InferenceToolResultContent {
                parts: vec![
                    pb::InferenceToolResultPart {
                        tool_call_id: "call-none".into(),
                        tool_name: "Shell".into(),
                        result: None,
                        is_error: false,
                        experimental_content: Vec::new(),
                        provider_options: None,
                        cursor_tool_call_is_error: None,
                    },
                    pb::InferenceToolResultPart {
                        tool_call_id: "call-num".into(),
                        tool_name: "Shell".into(),
                        result: Some(prost_value(&json!(42))),
                        is_error: false,
                        experimental_content: Vec::new(),
                        provider_options: None,
                        cursor_tool_call_is_error: None,
                    },
                ],
            },
        )),
        ..Default::default()
    };
    let tool = |name: &str, parameters| pb::InferenceAgentTool {
        name: name.into(),
        description: "tool".into(),
        parameters,
        ..Default::default()
    };
    let request = pb::InferenceStreamRequest {
        messages: vec![
            system_parts,
            text_message(pb::InferenceMessageRole::System, "sys2"),
            user_fallback,
            tool_text_without_content,
            tool_results,
        ],
        tools: vec![
            tool("", None),
            tool("NoSchema", None),
            tool(
                "Wrapped",
                json_struct(json!({"jsonSchema": {"type": "object", "properties": {}}})),
            ),
            tool(
                "Raw",
                json_struct(json!({"type": "object", "properties": {}})),
            ),
        ],
        ..Default::default()
    };
    inference::run(
        store,
        Arc::new(provider.clone()),
        hub,
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request,
        },
    )
    .await
    .unwrap();

    let asked = &provider.requests()[0];
    assert_eq!(asked.prompt.instructions, "sys1\n\nsys2");
    assert_eq!(asked.prompt.tools.len(), 3);
    assert_eq!(asked.prompt.tools[0].name, "NoSchema");
    assert_eq!(
        asked.prompt.tools[0].parameters,
        json!({"type": "object", "properties": {}})
    );
    assert_eq!(asked.prompt.tools[1].name, "Wrapped");
    assert_eq!(
        asked.prompt.tools[1].parameters,
        json!({"type": "object", "properties": {}})
    );
    assert_eq!(asked.prompt.tools[2].name, "Raw");

    assert_eq!(asked.history.len(), 4);
    assert!(matches!(
        &asked.history[0].content,
        ProjectedContent::Parts(parts)
            if matches!(&parts[0], ContentPart::Text { text } if text == "user part")
    ));
    assert_eq!(asked.history[1].role, Role::Tool);
    assert!(matches!(
        &asked.history[1].content,
        ProjectedContent::Parts(parts)
            if matches!(&parts[0], ContentPart::Text { text } if text == "tool note")
    ));
    let ProjectedContent::ToolResult(empty) = &asked.history[2].content else {
        panic!("empty tool result expected");
    };
    assert_eq!(empty.content, "");
    let ProjectedContent::ToolResult(number) = &asked.history[3].content else {
        panic!("numeric tool result expected");
    };
    assert_eq!(number.content, "42.0");
}

#[tokio::test]
async fn unknown_model_is_a_protocol_error_without_calling_the_provider() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let provider = fake_provider::FakeProvider::default();
    let hub = InferenceHub::default();
    let error = inference::run(
        store,
        Arc::new(provider.clone()),
        hub,
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some("missing-model-hash".into()),
            requested_model: None,
            request: pb::InferenceStreamRequest {
                messages: vec![text_message(pb::InferenceMessageRole::User, "hello")],
                ..Default::default()
            },
        },
    )
    .await
    .unwrap_err();
    assert!(error
        .to_string()
        .contains("unknown BYOK model: missing-model-hash"));
    assert!(provider.requests().is_empty());
}

#[tokio::test]
async fn default_model_id_uses_the_first_configured_model() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call".into(),
        },
        ModelEvent::Done(FinishReason::Stop),
    ]);
    let hub = InferenceHub::default();
    inference::run(
        store,
        Arc::new(provider.clone()),
        hub,
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: None,
            requested_model: None,
            request: pb::InferenceStreamRequest {
                model_id: Some("default".into()),
                messages: vec![text_message(pb::InferenceMessageRole::User, "hello")],
                ..Default::default()
            },
        },
    )
    .await
    .unwrap();
    assert_eq!(provider.requests().len(), 1);
    assert_eq!(provider.requests()[0].model.model_id, model.model_hash);
}

#[tokio::test]
async fn unfinished_tool_call_is_flushed_complete_at_finish() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call".into(),
        },
        ModelEvent::ToolCallStart {
            index: 0,
            call_id: "call-1".into(),
            name: "Shell".into(),
        },
        ModelEvent::ToolCallArgumentsDelta {
            index: 0,
            delta: "{\"command\":\"true\"}".into(),
        },
        ModelEvent::Done(FinishReason::Stop),
    ]);
    let hub = InferenceHub::default();
    inference::run(
        store,
        Arc::new(provider),
        hub.clone(),
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request: pb::InferenceStreamRequest {
                messages: vec![text_message(pb::InferenceMessageRole::User, "hello")],
                ..Default::default()
            },
        },
    )
    .await
    .unwrap();

    let frames = server_frames(&hub).await;
    let inner = responses(&frames);
    assert!(inner.iter().any(|response| matches!(
        response.response.as_ref(),
        Some(pb::inference_stream_response::Response::ToolCallPart(part))
            if part.is_complete && part.tool_call_id == "call-1" && part.tool_name == "Shell"
    )));
    let info = inner
        .iter()
        .find_map(|response| match response.response.as_ref() {
            Some(pb::inference_stream_response::Response::ResponseInfo(info)) => Some(info),
            _ => None,
        })
        .expect("response_info");
    assert_eq!(info.messages[0].tool_calls[0].tool_call_id, "call-1");
    assert!(matches!(
        frames.last().and_then(|frame| frame.message.as_ref()),
        Some(pb::run_inference_server_message::Message::InvocationEnd(end)) if end.error.is_none()
    ));
}

#[tokio::test]
async fn empty_thinking_and_text_deltas_are_ignored() {
    let (_directory, store) = fixtures::temp_store().await;
    store
        .create_model(&model_input(ModelType::OpenAi, OPENAI_CHAT_ENDPOINT))
        .await
        .unwrap();
    let model = store.models().await.unwrap().into_iter().next().unwrap();
    let provider = fake_provider::FakeProvider::default();
    provider.push(vec![
        ModelEvent::Start {
            model_call_id: "provider-call".into(),
        },
        ModelEvent::ThinkingStart,
        ModelEvent::ThinkingDelta(String::new()),
        ModelEvent::ThinkingEnd,
        ModelEvent::TextStart,
        ModelEvent::TextDelta(String::new()),
        ModelEvent::TextDelta("hi".into()),
        ModelEvent::TextEnd,
        ModelEvent::Done(FinishReason::Stop),
    ]);
    let hub = InferenceHub::default();
    inference::run(
        store,
        Arc::new(provider),
        hub.clone(),
        Invocation {
            request_id: "request".into(),
            invocation_id: "invocation".into(),
            conversation_id: "conversation".into(),
            resolved_model: Some(model.model_hash.clone()),
            requested_model: None,
            request: pb::InferenceStreamRequest {
                messages: vec![text_message(pb::InferenceMessageRole::User, "hello")],
                ..Default::default()
            },
        },
    )
    .await
    .unwrap();

    let frames = server_frames(&hub).await;
    let inner = responses(&frames);
    assert!(inner.iter().all(|response| !matches!(
        response.response.as_ref(),
        Some(pb::inference_stream_response::Response::ThinkingPart(_))
    )));
    let text: String = inner
        .iter()
        .filter_map(|response| match response.response.as_ref() {
            Some(pb::inference_stream_response::Response::TextPart(part)) if !part.is_final => {
                Some(part.text.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(text, "hi");
}
