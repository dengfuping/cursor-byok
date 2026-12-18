//! Projects an InferenceStreamRequest onto the provider-independent ModelRequest.

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};

use crate::{
    cursor::protocol::proto::inference::v1 as pb,
    model::{
        normalize_tool_name, ContentPart, ModelRequest, ModelSpec, ProjectedContent,
        ProjectedMessage, PromptSpec, ProviderReplayState, ProviderType, Role, ToolCallContent,
        ToolDefinition, ToolResultContent,
    },
    Error, Result,
};

use super::values::{json_struct, json_value};

pub(super) fn build_model_request(
    request: &pb::InferenceStreamRequest,
    mut model: ModelSpec,
    provider_type: ProviderType,
    run_requested_model: Option<&pb::InferenceRequestedModel>,
) -> Result<ModelRequest> {
    if let Some(config) = &request.model_config {
        if let Some(max_tokens) = config.max_tokens.filter(|value| *value > 0) {
            model.max_output_tokens = Some(max_tokens as u64);
        }
    }
    if let Some(requested) = run_requested_model {
        apply_requested_model(&mut model, requested)?;
    }
    if let Some(requested) = &request.requested_model {
        apply_requested_model(&mut model, requested)?;
    }
    let tools = convert_tools(&request.tools)?;
    let (instructions, history) = convert_messages(&request.messages, provider_type)?;
    Ok(ModelRequest {
        prompt: PromptSpec {
            instructions,
            tools,
        },
        model,
        history,
    })
}

fn apply_requested_model(
    model: &mut ModelSpec,
    requested: &pb::InferenceRequestedModel,
) -> Result<()> {
    if requested.max_mode && !model.reasoning.enabled {
        model.reasoning.enabled = true;
    }
    for parameter in &requested.parameters {
        match parameter.id.as_str() {
            "effort" | "reasoning" => {
                let effort = parameter.value.trim();
                if effort.eq_ignore_ascii_case("none") || effort.eq_ignore_ascii_case("off") {
                    model.reasoning.enabled = false;
                    model.reasoning.effort = None;
                } else if !effort.is_empty() {
                    model.reasoning.enabled = true;
                    model.reasoning.effort = Some(effort.to_owned());
                }
            }
            "thinking" => match parameter.value.trim() {
                "true" => model.reasoning.enabled = true,
                "false" => model.reasoning.enabled = false,
                _ => {
                    return Err(Error::Protocol(format!(
                        "invalid Cursor boolean model parameter thinking={}",
                        parameter.value
                    )))
                }
            },
            "fast" => {
                model.latency = if parameter.value.trim().eq_ignore_ascii_case("true") {
                    crate::model::ModelLatency::Fast
                } else {
                    crate::model::ModelLatency::Standard
                };
            }
            "context" => {
                let tokens =
                    crate::model::parse_token_count(&parameter.value).ok_or_else(|| {
                        Error::Protocol(format!(
                            "invalid Cursor context token count: {}",
                            parameter.value
                        ))
                    })?;
                model.context_window_tokens = Some(tokens);
            }
            _ => {}
        }
    }
    Ok(())
}

fn convert_tools(tools: &[pb::InferenceAgentTool]) -> Result<Vec<ToolDefinition>> {
    let mut definitions = Vec::with_capacity(tools.len());
    for tool in tools {
        if tool.name.is_empty() {
            continue;
        }
        // The official host wraps the JSON Schema in a Struct with a single
        // `jsonSchema` member. Some clients send the schema itself; accept both.
        let parameters = match tool.parameters.as_ref() {
            Some(parameters) => {
                let value = json_struct(parameters);
                match value.get("jsonSchema") {
                    Some(schema) => schema.clone(),
                    None => value,
                }
            }
            None => json!({"type": "object", "properties": {}}),
        };
        definitions.push(ToolDefinition {
            name: normalize_tool_name(&tool.name),
            description: tool.description.clone(),
            parameters,
        });
    }
    Ok(definitions)
}

pub(super) fn convert_messages(
    messages: &[pb::InferenceCoreMessage],
    provider_type: ProviderType,
) -> Result<(String, Vec<ProjectedMessage>)> {
    let mut instructions = String::new();
    let mut history = Vec::new();
    for (index, message) in messages.iter().enumerate() {
        let role = pb::InferenceMessageRole::try_from(message.role)
            .unwrap_or(pb::InferenceMessageRole::Unspecified);
        match role {
            pb::InferenceMessageRole::System => {
                let text = text_content(message);
                if !text.is_empty() {
                    if !instructions.is_empty() {
                        instructions.push_str("\n\n");
                    }
                    instructions.push_str(&text);
                }
            }
            pb::InferenceMessageRole::Assistant => {
                if let Some(message) = assistant_message(message, index, provider_type)? {
                    history.push(message);
                }
            }
            pb::InferenceMessageRole::Tool => {
                convert_tool_message(message, index, &mut history)?;
            }
            pb::InferenceMessageRole::User | pb::InferenceMessageRole::Unspecified => {
                let parts = user_parts(message)?;
                history.push(ProjectedMessage {
                    message_id: format!("inference:{index}"),
                    role: Role::User,
                    content: ProjectedContent::Parts(parts),
                });
            }
        }
    }
    Ok((instructions, history))
}

fn assistant_message(
    message: &pb::InferenceCoreMessage,
    index: usize,
    provider_type: ProviderType,
) -> Result<Option<ProjectedMessage>> {
    let text = text_content(message);
    let calls = message
        .tool_calls
        .iter()
        .enumerate()
        .map(|(call_index, call)| tool_call_content(call, call_index))
        .collect::<Result<Vec<_>>>()?;
    let thinking = message
        .reasoning_parts
        .iter()
        .map(|part| part.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let replay_state = message
        .anthropic_native_content
        .as_deref()
        .and_then(|value| serde_json::from_str::<ProviderReplayState>(value).ok())
        .filter(|state| state.provider_kind == replay_kind(provider_type))
        .or_else(|| reasoning_replay_state(provider_type, &message.reasoning_parts));
    if text.is_empty() && thinking.is_empty() && calls.is_empty() && replay_state.is_none() {
        return Ok(None);
    }
    Ok(Some(ProjectedMessage {
        message_id: format!("inference:{index}"),
        role: Role::Assistant,
        content: ProjectedContent::Assistant {
            text,
            thinking,
            replay_state,
            calls,
        },
    }))
}

fn tool_call_content(call: &pb::InferenceToolCall, index: usize) -> Result<ToolCallContent> {
    let arguments = match call.args.as_ref() {
        Some(args) => json_struct(args),
        None => match call.raw_tool_call_args.as_deref() {
            Some(raw) if !raw.trim().is_empty() => serde_json::from_str(raw).map_err(|error| {
                Error::Protocol(format!(
                    "inference tool call args are not valid JSON: {error}"
                ))
            })?,
            _ => json!({}),
        },
    };
    if !arguments.is_object() {
        return Err(Error::Protocol(
            "inference tool call args must be a JSON object".into(),
        ));
    }
    Ok(ToolCallContent {
        index,
        call_id: call.tool_call_id.clone(),
        name: normalize_tool_name(&call.tool_name),
        arguments,
    })
}

fn convert_tool_message(
    message: &pb::InferenceCoreMessage,
    index: usize,
    history: &mut Vec<ProjectedMessage>,
) -> Result<()> {
    let Some(pb::inference_core_message::Content::ToolContent(content)) = message.content.as_ref()
    else {
        // A tool-role message without tool results has no call id to match. Keep
        // its text as a user-visible tool-role part through the generic path.
        history.push(ProjectedMessage {
            message_id: format!("inference:{index}"),
            role: Role::Tool,
            content: ProjectedContent::Parts(vec![ContentPart::Text {
                text: text_content(message),
            }]),
        });
        return Ok(());
    };
    for (part_index, part) in content.parts.iter().enumerate() {
        let provider_parts = convert_content_parts(&part.experimental_content)?;
        history.push(ProjectedMessage {
            message_id: format!("inference:{index}:tool:{part_index}"),
            role: Role::Tool,
            content: ProjectedContent::ToolResult(ToolResultContent {
                call_id: part.tool_call_id.clone(),
                name: normalize_tool_name(&part.tool_name),
                content: tool_result_text(part.result.as_ref()),
                is_error: part.is_error || part.cursor_tool_call_is_error.unwrap_or(false),
                image: None,
                provider_parts,
            }),
        });
    }
    Ok(())
}

fn tool_result_text(result: Option<&prost_types::Value>) -> String {
    match result {
        None => String::new(),
        Some(value) => match json_value(value) {
            Value::String(text) => text,
            other => serde_json::to_string(&other).unwrap_or_default(),
        },
    }
}

fn text_content(message: &pb::InferenceCoreMessage) -> String {
    match message.content.as_ref() {
        Some(pb::inference_core_message::Content::Text(text)) if !text.is_empty() => text.clone(),
        Some(pb::inference_core_message::Content::Parts(parts)) => parts
            .parts
            .iter()
            .filter_map(|part| match part.part.as_ref() {
                Some(pb::inference_content_part::Part::Text(text)) => Some(text.text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(""),
        Some(pb::inference_core_message::Content::ToolContent(_)) => String::new(),
        _ => message.assistant_text_parts.join(""),
    }
}

fn user_parts(message: &pb::InferenceCoreMessage) -> Result<Vec<ContentPart>> {
    match message.content.as_ref() {
        Some(pb::inference_core_message::Content::Parts(parts)) => {
            convert_content_parts(&parts.parts)
        }
        Some(pb::inference_core_message::Content::Text(text)) => {
            Ok(vec![ContentPart::Text { text: text.clone() }])
        }
        _ => Ok(vec![ContentPart::Text {
            text: text_content(message),
        }]),
    }
}

fn convert_content_parts(parts: &[pb::InferenceContentPart]) -> Result<Vec<ContentPart>> {
    let mut output = Vec::with_capacity(parts.len());
    for part in parts {
        match part.part.as_ref() {
            Some(pb::inference_content_part::Part::Text(text)) => {
                output.push(ContentPart::Text {
                    text: text.text.clone(),
                });
            }
            Some(pb::inference_content_part::Part::Image(image)) => {
                output.push(ContentPart::Image {
                    mime_type: image
                        .mime_type
                        .clone()
                        .filter(|value| !value.is_empty())
                        .unwrap_or_else(|| "image/png".into()),
                    data: decode_image_data(&image.data)?,
                });
            }
            Some(pb::inference_content_part::Part::File(file)) => {
                let decoded = decode_image_data(&file.data)?;
                if file.media_type.starts_with("image/") {
                    output.push(ContentPart::Image {
                        mime_type: file.media_type.clone(),
                        data: decoded,
                    });
                } else {
                    let text = String::from_utf8(decoded).map_err(|error| {
                        Error::Protocol(format!("inference file is not UTF-8: {error}"))
                    })?;
                    let label = file.filename.as_deref().unwrap_or("file");
                    output.push(ContentPart::Text {
                        text: format!("[{label}]\n{text}"),
                    });
                }
            }
            None => {}
        }
    }
    Ok(output)
}

fn decode_image_data(encoded: &str) -> Result<Vec<u8>> {
    let payload = encoded
        .split_once(',')
        .filter(|(prefix, _)| prefix.starts_with("data:"))
        .map_or(encoded, |(_, payload)| payload);
    STANDARD
        .decode(payload)
        .map_err(|error| Error::Protocol(format!("inference image data is not base64: {error}")))
}

fn replay_kind(provider_type: ProviderType) -> &'static str {
    match provider_type {
        ProviderType::Anthropic => "anthropic",
        ProviderType::OpenAiResponses => "openai_responses",
        ProviderType::OpenAiChat => "openai_chat",
        ProviderType::Plugin => "plugin",
    }
}

pub(super) fn reasoning_replay_state(
    provider_type: ProviderType,
    parts: &[pb::InferenceReasoningPart],
) -> Option<ProviderReplayState> {
    if parts.is_empty() {
        return None;
    }
    match provider_type {
        ProviderType::Anthropic => {
            let mut blocks = Vec::new();
            for part in parts {
                if part.is_redacted {
                    blocks.push(json!({
                        "type": "redacted_thinking",
                        "data": part.redacted_data.clone().unwrap_or_default(),
                    }));
                } else if part
                    .signature
                    .as_deref()
                    .is_some_and(|value| !value.is_empty())
                {
                    blocks.push(json!({
                        "type": "thinking",
                        "thinking": part.text,
                        "signature": part.signature,
                    }));
                }
            }
            (!blocks.is_empty()).then(|| ProviderReplayState {
                provider_kind: "anthropic".into(),
                value: json!({"blocks": blocks}),
            })
        }
        ProviderType::OpenAiResponses => {
            let items = parts
                .iter()
                .filter_map(|part| {
                    part.signature
                        .as_deref()
                        .and_then(|signature| serde_json::from_str::<Value>(signature).ok())
                })
                .filter(|item| item.get("type").and_then(Value::as_str) == Some("reasoning"))
                .collect::<Vec<_>>();
            (!items.is_empty()).then(|| ProviderReplayState {
                provider_kind: "openai_responses".into(),
                value: json!({"items": items}),
            })
        }
        ProviderType::OpenAiChat => {
            let reasoning = parts
                .iter()
                .map(|part| part.text.as_str())
                .collect::<String>();
            (!reasoning.is_empty()).then(|| ProviderReplayState {
                provider_kind: "openai_chat".into(),
                value: json!({"reasoning_content": reasoning}),
            })
        }
        ProviderType::Plugin => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_kind_names_every_provider_protocol() {
        assert_eq!(replay_kind(ProviderType::Anthropic), "anthropic");
        assert_eq!(
            replay_kind(ProviderType::OpenAiResponses),
            "openai_responses"
        );
        assert_eq!(replay_kind(ProviderType::OpenAiChat), "openai_chat");
        assert_eq!(replay_kind(ProviderType::Plugin), "plugin");
    }

    #[test]
    fn reasoning_replay_state_covers_anthropic_blocks_and_empty_parts() {
        let parts = vec![
            pb::InferenceReasoningPart {
                text: "thought".into(),
                signature: Some("sig-1".into()),
                ..Default::default()
            },
            pb::InferenceReasoningPart {
                is_redacted: true,
                redacted_data: Some("encrypted".into()),
                ..Default::default()
            },
            pb::InferenceReasoningPart {
                text: "unsigned-is-skipped".into(),
                ..Default::default()
            },
        ];
        let state =
            reasoning_replay_state(ProviderType::Anthropic, &parts).expect("anthropic state");
        assert_eq!(state.provider_kind, "anthropic");
        assert_eq!(state.value["blocks"].as_array().unwrap().len(), 2);
        assert_eq!(
            state.value["blocks"][0],
            serde_json::json!({"type": "thinking", "thinking": "thought", "signature": "sig-1"})
        );
        assert_eq!(
            state.value["blocks"][1],
            serde_json::json!({"type": "redacted_thinking", "data": "encrypted"})
        );
        assert!(reasoning_replay_state(ProviderType::Anthropic, &[]).is_none());
        assert!(reasoning_replay_state(
            ProviderType::Anthropic,
            &[pb::InferenceReasoningPart {
                text: "unsigned".into(),
                ..Default::default()
            }]
        )
        .is_none());
    }

    #[test]
    fn reasoning_replay_state_covers_openai_responses_openai_chat_and_plugin() {
        let reasoning_item = serde_json::to_string(&serde_json::json!({
            "type": "reasoning",
            "id": "rs_1",
            "encrypted_content": "enc"
        }))
        .unwrap();
        let parts = vec![
            pb::InferenceReasoningPart {
                text: "thought".into(),
                signature: Some(reasoning_item),
                ..Default::default()
            },
            pb::InferenceReasoningPart {
                text: "ignored".into(),
                signature: Some(
                    serde_json::to_string(&serde_json::json!({"type": "message"})).unwrap(),
                ),
                ..Default::default()
            },
            pb::InferenceReasoningPart {
                signature: Some("not-json".into()),
                ..Default::default()
            },
        ];
        let state =
            reasoning_replay_state(ProviderType::OpenAiResponses, &parts).expect("responses state");
        assert_eq!(state.provider_kind, "openai_responses");
        assert_eq!(state.value["items"].as_array().unwrap().len(), 1);
        assert_eq!(state.value["items"][0]["id"], serde_json::json!("rs_1"));

        let chat = reasoning_replay_state(ProviderType::OpenAiChat, &parts).expect("chat state");
        assert_eq!(chat.provider_kind, "openai_chat");
        assert_eq!(
            chat.value["reasoning_content"],
            serde_json::json!("thoughtignored")
        );

        assert!(reasoning_replay_state(ProviderType::Plugin, &parts).is_none());
        assert!(reasoning_replay_state(ProviderType::OpenAiChat, &[]).is_none());
    }
}
