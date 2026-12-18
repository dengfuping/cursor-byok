//! Encodes provider stream events as InferenceStreamResponse frames.

use std::collections::BTreeMap;

use futures_util::StreamExt;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::{
    cursor::{protocol::proto::inference::v1 as pb, transport::InferenceHub},
    model::{ProviderReplayState, Usage},
    provider::ModelEvent,
    Error, Result,
};

use super::values::prost_struct_from_value;

use pb::inference_stream_response::Response;
use pb::run_inference_server_message::Message as Server;

const ASSISTANT_ROLE: i32 = 2;

/// The Cursor client uses the response_info message over its own buffer as
/// the canonical assistant message. Keep the same text/tool/reasoning data
/// the stream already carried so a replay can reconstruct it exactly.
struct CompletedTool {
    index: usize,
    call: pb::InferenceToolCall,
}

struct OpenTool {
    call_id: String,
    name: String,
    arguments: String,
}

struct Encoder {
    hub: InferenceHub,
    request_id: String,
    invocation_id: String,
    model_id: String,
    context_window_tokens: Option<u64>,
    open_text: String,
    text_parts: Vec<String>,
    pending_tools: BTreeMap<usize, OpenTool>,
    pending_order: Vec<usize>,
    active_tool: Option<usize>,
    queued_completions: Vec<pb::InferenceToolCallStreamPart>,
    completed: Vec<CompletedTool>,
    usage: Option<Usage>,
    replay_state: Option<ProviderReplayState>,
    thinking: String,
    text_estimate: i64,
}

pub(super) async fn consume(
    mut stream: crate::provider::ProviderStream,
    hub: InferenceHub,
    request_id: String,
    invocation_id: String,
    model_id: String,
    context_window_tokens: Option<u64>,
    cancellation: CancellationToken,
) -> Result<()> {
    let mut encoder = Encoder {
        hub,
        request_id,
        invocation_id,
        model_id,
        context_window_tokens,
        open_text: String::new(),
        text_parts: Vec::new(),
        pending_tools: BTreeMap::new(),
        pending_order: Vec::new(),
        active_tool: None,
        queued_completions: Vec::new(),
        completed: Vec::new(),
        usage: None,
        replay_state: None,
        thinking: String::new(),
        text_estimate: 0,
    };
    let mut heartbeat = tokio::time::interval(std::time::Duration::from_secs(10));
    heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    heartbeat.tick().await;
    loop {
        let next = tokio::select! {
            biased;
            () = cancellation.cancelled() => {
                tracing::info!(request_id = %encoder.request_id, "run inference invocation cancelled");
                return Ok(());
            }
            _ = heartbeat.tick() => {
                encoder.send_heartbeat().await;
                continue;
            }
            next = stream.next() => next,
        };
        let Some(next) = next else {
            let error = Error::Provider("provider stream ended without Done".into());
            encoder.fail(error.to_string().as_str()).await?;
            return Err(error);
        };
        match next {
            Ok(ModelEvent::Done(_reason)) => {
                return encoder.finish().await;
            }
            Ok(event) => encoder.event(event).await?,
            Err(error) => {
                encoder.fail(error.to_string().as_str()).await?;
                return Err(error);
            }
        }
    }
}

impl Encoder {
    async fn event(&mut self, event: ModelEvent) -> Result<()> {
        match event {
            ModelEvent::Start { .. } => {}
            ModelEvent::TextStart => {
                self.flush_open_text().await?;
            }
            ModelEvent::TextDelta(delta) => {
                if delta.is_empty() {
                    return Ok(());
                }
                self.text_estimate += estimate_tokens(&delta);
                self.open_text.push_str(&delta);
                self.send_response(text_response(&delta, false)).await;
            }
            ModelEvent::TextEnd => {
                self.flush_open_text().await?;
                self.send_response(text_response("", true)).await;
            }
            ModelEvent::ThinkingStart => {
                self.thinking.clear();
            }
            ModelEvent::ThinkingDelta(delta) => {
                if delta.is_empty() {
                    return Ok(());
                }
                self.thinking.push_str(&delta);
                self.send_response(thinking_response(&delta)).await;
            }
            ModelEvent::ThinkingEnd => {}
            ModelEvent::ToolCallStart {
                index,
                call_id,
                name,
            } => {
                self.pending_tools.insert(
                    index,
                    OpenTool {
                        call_id,
                        name,
                        arguments: String::new(),
                    },
                );
                self.pending_order.push(index);
                self.activate_next_tool().await;
            }
            ModelEvent::ToolCallArgumentsDelta { index, delta } => {
                let active = self.active_tool == Some(index);
                let call_id = {
                    let Some(tool) = self.pending_tools.get_mut(&index) else {
                        return Err(Error::Protocol(
                            "provider emitted tool arguments without an open tool".into(),
                        ));
                    };
                    tool.arguments.push_str(&delta);
                    tool.call_id.clone()
                };
                if active {
                    self.send_response(tool_call_part(&call_id, "", &delta, false, Some(index)))
                        .await;
                }
            }
            ModelEvent::ToolCallEnd { index } => {
                let Some(tool) = self.pending_tools.remove(&index) else {
                    return Err(Error::Protocol(
                        "provider ended a tool call that is not open".into(),
                    ));
                };
                self.completed.push(CompletedTool {
                    index,
                    call: tool_call_value(&tool.call_id, &tool.name, &tool.arguments),
                });
                if self.active_tool == Some(index) {
                    self.send_response(tool_call_part(
                        &tool.call_id,
                        &tool.name,
                        &tool.arguments,
                        true,
                        Some(index),
                    ))
                    .await;
                    self.active_tool = None;
                    self.drain_queued_completions().await;
                    self.activate_next_tool().await;
                } else {
                    let response = tool_call_part(
                        &tool.call_id,
                        &tool.name,
                        &tool.arguments,
                        true,
                        Some(index),
                    );
                    if let Some(Response::ToolCallPart(part)) = response.response {
                        self.queued_completions.push(part);
                    }
                }
            }
            ModelEvent::Usage(usage) => self.usage = Some(usage),
            ModelEvent::ProviderReplayState(state) => self.replay_state = Some(state),
            ModelEvent::Done(_) => {}
        }
        Ok(())
    }

    async fn flush_open_text(&mut self) -> Result<()> {
        if !self.open_text.is_empty() {
            self.text_parts.push(std::mem::take(&mut self.open_text));
        }
        Ok(())
    }

    async fn activate_next_tool(&mut self) {
        if self.active_tool.is_some() {
            return;
        }
        let Some(index) = self
            .pending_order
            .iter()
            .copied()
            .find(|index| self.pending_tools.contains_key(index))
        else {
            return;
        };
        let (call_id, name, arguments) = {
            let tool = &self.pending_tools[&index];
            (
                tool.call_id.clone(),
                tool.name.clone(),
                tool.arguments.clone(),
            )
        };
        self.active_tool = Some(index);
        self.send_response(tool_call_part(&call_id, &name, "", false, Some(index)))
            .await;
        if !arguments.is_empty() {
            self.send_response(tool_call_part(&call_id, "", &arguments, false, Some(index)))
                .await;
        }
    }

    async fn drain_queued_completions(&mut self) {
        let queued = std::mem::take(&mut self.queued_completions);
        for part in queued {
            self.send_response(pb::InferenceStreamResponse {
                response: Some(Response::ToolCallPart(part)),
                ..Default::default()
            })
            .await;
        }
    }

    async fn flush_pending_tools_to_wire(&mut self) {
        if let Some(index) = self.active_tool.take() {
            if let Some(tool) = self.pending_tools.remove(&index) {
                self.completed.push(CompletedTool {
                    index,
                    call: tool_call_value(&tool.call_id, &tool.name, &tool.arguments),
                });
                self.send_response(tool_call_part(
                    &tool.call_id,
                    &tool.name,
                    &tool.arguments,
                    true,
                    Some(index),
                ))
                .await;
            }
        }
        self.drain_queued_completions().await;
        let mut remaining: Vec<usize> = std::mem::take(&mut self.pending_order)
            .into_iter()
            .filter(|index| self.pending_tools.contains_key(index))
            .collect();
        for index in remaining.drain(..) {
            if let Some(tool) = self.pending_tools.remove(&index) {
                self.completed.push(CompletedTool {
                    index,
                    call: tool_call_value(&tool.call_id, &tool.name, &tool.arguments),
                });
                self.send_response(tool_call_part(
                    &tool.call_id,
                    &tool.name,
                    &tool.arguments,
                    true,
                    Some(index),
                ))
                .await;
            }
        }
    }

    async fn finish(&mut self) -> Result<()> {
        self.flush_open_text().await?;
        self.flush_pending_tools_to_wire().await;
        let mut completed = std::mem::take(&mut self.completed);
        completed.sort_by_key(|tool| tool.index);
        let calls: Vec<_> = completed.into_iter().map(|tool| tool.call).collect();
        let text = self.text_parts.concat();
        if !text.is_empty() || !calls.is_empty() || !self.thinking.is_empty() {
            let info = self.response_info(text, calls);
            self.send_response(pb::InferenceStreamResponse {
                response: Some(Response::ResponseInfo(info)),
                ..Default::default()
            })
            .await;
        }
        if let Some(usage) = self.usage.take() {
            self.send_usage(usage).await;
        }
        self.end(None).await?;
        Ok(())
    }

    async fn fail(&mut self, message: &str) -> Result<()> {
        let input_limit = is_context_overflow(message);
        self.send_response(pb::InferenceStreamResponse {
            response: Some(Response::Error(pb::InferenceStreamError {
                message: message.into(),
                code: if input_limit {
                    "context_length_exceeded".into()
                } else {
                    String::new()
                },
                is_input_token_limit_error: input_limit,
                error_type: if input_limit {
                    pb::InferenceStreamErrorType::InputTokenLimit as i32
                } else {
                    0
                },
                ..Default::default()
            })),
            ..Default::default()
        })
        .await;
        // 3.35.4's invocation queue throws its terminal error after yielding
        // queued frames, replacing the stream error that carries the input-token
        // limit classification. End cleanly so the client keeps that error.
        self.end(None).await
    }

    async fn end(&self, error: Option<pb::RunInferenceInvocationError>) -> Result<()> {
        self.hub
            .publish(
                &self.request_id,
                &pb::RunInferenceServerMessage {
                    message: Some(Server::InvocationEnd(pb::RunInferenceInvocationEnd {
                        invocation_id: self.invocation_id.clone(),
                        error,
                        delta_refused: None,
                    })),
                },
            )
            .await
    }

    async fn send_heartbeat(&self) {
        let frame = pb::RunInferenceServerMessage {
            message: Some(Server::Heartbeat(pb::RunInferenceHeartbeat::default())),
        };
        if let Err(error) = self.hub.publish(&self.request_id, &frame).await {
            tracing::warn!(request_id = %self.request_id, %error, "cannot publish inference heartbeat");
        }
    }

    async fn send_response(&self, response: pb::InferenceStreamResponse) {
        let frame = pb::RunInferenceServerMessage {
            message: Some(Server::InvocationResponse(
                pb::RunInferenceInvocationResponse {
                    invocation_id: self.invocation_id.clone(),
                    response: Some(response),
                },
            )),
        };
        if let Err(error) = self.hub.publish(&self.request_id, &frame).await {
            tracing::warn!(request_id = %self.request_id, %error, "cannot publish inference response");
        }
    }

    async fn send_usage(&self, usage: Usage) {
        let prompt = usage.context_input_tokens.or(usage.input_tokens);
        let completion = usage.output_tokens;
        let total = usage.total_tokens.or_else(|| match (prompt, completion) {
            (Some(prompt), Some(completion)) => Some(prompt.saturating_add(completion)),
            (Some(prompt), None) => Some(prompt),
            (None, Some(completion)) => Some(completion),
            (None, None) => None,
        });
        self.send_response(pb::InferenceStreamResponse {
            response: Some(Response::Usage(pb::InferenceUsageInfo {
                prompt_tokens: to_i32(prompt.unwrap_or_default()),
                completion_tokens: to_i32(completion.unwrap_or_default()),
                total_tokens: total.map(to_i32),
            })),
            ..Default::default()
        })
        .await;
        self.send_response(pb::InferenceStreamResponse {
            response: Some(Response::ExtendedUsage(pb::InferenceExtendedUsageInfo {
                input_tokens: to_i32(usage.input_tokens.unwrap_or_default()),
                output_tokens: to_i32(completion.unwrap_or_default()),
                cache_read_tokens: to_i32(usage.cache_read_tokens.unwrap_or_default()),
                cache_write_tokens: to_i32(usage.cache_write_tokens.unwrap_or_default()),
                max_tokens: to_i32(self.context_window_tokens.unwrap_or_default()),
                reasoning_tokens: usage.reasoning_tokens.map(to_i32),
                context_input_tokens: usage.context_input_tokens.map(to_i32),
            })),
            ..Default::default()
        })
        .await;
    }

    fn response_info(
        &self,
        text: String,
        tool_calls: Vec<pb::InferenceToolCall>,
    ) -> pb::InferenceResponseInfo {
        let reasoning_parts = self.reasoning_parts();
        let mut order = Vec::new();
        order.extend(std::iter::repeat_n(
            pb::InferenceAssistantPartKind::Reasoning as i32,
            reasoning_parts.len(),
        ));
        if !text.is_empty() {
            order.push(pb::InferenceAssistantPartKind::Text as i32);
        }
        order.extend(std::iter::repeat_n(
            pb::InferenceAssistantPartKind::ToolCall as i32,
            tool_calls.len(),
        ));
        let bucketed = is_bucketed_part_order(&order);
        let (assistant_part_order, assistant_text_parts) = if bucketed {
            (Vec::new(), Vec::new())
        } else {
            (
                order,
                if text.is_empty() {
                    Vec::new()
                } else {
                    vec![text.clone()]
                },
            )
        };
        let native = self
            .replay_state
            .as_ref()
            .filter(|state| state.provider_kind != "anthropic")
            .and_then(|state| serde_json::to_string(state).ok());
        let id = format!("{}-assistant", self.invocation_id);
        pb::InferenceResponseInfo {
            id: id.clone(),
            model: self.model_id.clone(),
            created_at: crate::store::now_ms(),
            messages: vec![pb::InferenceResponseMessage {
                id,
                role: ASSISTANT_ROLE,
                content: (!text.is_empty()).then_some(text),
                tool_calls,
                reasoning_parts,
                assistant_part_order,
                assistant_text_parts,
                anthropic_native_content: native,
                ..Default::default()
            }],
            supports_self_summary: Some(true),
            ..Default::default()
        }
    }

    fn reasoning_parts(&self) -> Vec<pb::InferenceReasoningPart> {
        let mut parts = reasoning_parts_from_state(self.replay_state.as_ref());
        if parts.is_empty() && !self.thinking.is_empty() {
            parts.push(pb::InferenceReasoningPart {
                text: self.thinking.clone(),
                ..Default::default()
            });
        }
        for part in &mut parts {
            part.model_name = Some(self.model_id.clone());
        }
        parts
    }
}

fn is_context_overflow(message: &str) -> bool {
    let lowered = message.to_ascii_lowercase();
    lowered.contains("prompt is too long")
        || lowered.contains("context window exceeded")
        || lowered.contains("model_context_window_exceeded")
        || lowered.contains("context_length_exceeded")
        || (lowered.contains("maximum context length") && lowered.contains("token"))
}

fn parse_arguments(arguments: &str) -> Option<Value> {
    if arguments.trim().is_empty() {
        return Some(Value::Object(Default::default()));
    }
    serde_json::from_str::<Value>(arguments)
        .ok()
        .filter(Value::is_object)
}

fn tool_call_value(call_id: &str, name: &str, arguments: &str) -> pb::InferenceToolCall {
    let parsed = parse_arguments(arguments);
    pb::InferenceToolCall {
        tool_call_id: call_id.into(),
        tool_name: name.into(),
        args: parsed.and_then(|value| prost_struct_from_value(&value)),
        raw_tool_call_args: parse_arguments(arguments)
            .is_none()
            .then(|| arguments.into()),
    }
}

fn reasoning_parts_from_state(
    state: Option<&ProviderReplayState>,
) -> Vec<pb::InferenceReasoningPart> {
    let Some(state) = state else {
        return Vec::new();
    };
    match state.provider_kind.as_str() {
        "anthropic" => state
            .value
            .get("blocks")
            .and_then(Value::as_array)
            .map(|blocks| {
                blocks
                    .iter()
                    .filter_map(|block| match block.get("type").and_then(Value::as_str) {
                        Some("thinking") => Some(pb::InferenceReasoningPart {
                            text: block
                                .get("thinking")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_owned(),
                            signature: block
                                .get("signature")
                                .and_then(Value::as_str)
                                .map(str::to_owned),
                            ..Default::default()
                        }),
                        Some("redacted_thinking") => Some(pb::InferenceReasoningPart {
                            is_redacted: true,
                            redacted_data: block
                                .get("data")
                                .and_then(Value::as_str)
                                .map(str::to_owned),
                            ..Default::default()
                        }),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default(),
        "openai_responses" => state
            .value
            .get("items")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|item| pb::InferenceReasoningPart {
                        text: reasoning_item_text(item),
                        ..Default::default()
                    })
                    .collect()
            })
            .unwrap_or_default(),
        "openai_chat" => state
            .value
            .get("reasoning_content")
            .and_then(Value::as_str)
            .map(|text| {
                vec![pb::InferenceReasoningPart {
                    text: text.to_owned(),
                    ..Default::default()
                }]
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn reasoning_item_text(item: &Value) -> String {
    let mut text = String::new();
    for field in ["summary", "content"] {
        if let Some(parts) = item.get(field).and_then(Value::as_array) {
            for part in parts {
                if let Some(value) = part.get("text").and_then(Value::as_str) {
                    text.push_str(value);
                }
            }
        }
    }
    text
}

/// Mirrors the client rule: `reasoning* -> text? -> tool_call*` with at most
/// one text part is reconstructed without the explicit part-order arrays.
fn is_bucketed_part_order(order: &[i32]) -> bool {
    let reasoning = pb::InferenceAssistantPartKind::Reasoning as i32;
    let text = pb::InferenceAssistantPartKind::Text as i32;
    let tool_call = pb::InferenceAssistantPartKind::ToolCall as i32;
    let mut previous = 0_u8;
    let mut text_count = 0_usize;
    for kind in order {
        let rank = if *kind == reasoning {
            0
        } else if *kind == text {
            text_count += 1;
            if text_count > 1 {
                return false;
            }
            1
        } else if *kind == tool_call {
            2
        } else {
            return false;
        };
        if rank < previous {
            return false;
        }
        previous = rank;
    }
    true
}

fn text_response(text: &str, is_final: bool) -> pb::InferenceStreamResponse {
    pb::InferenceStreamResponse {
        response: Some(Response::TextPart(pb::InferenceTextStreamPart {
            text: text.into(),
            is_final,
        })),
        ..Default::default()
    }
}

fn thinking_response(text: &str) -> pb::InferenceStreamResponse {
    pb::InferenceStreamResponse {
        response: Some(Response::ThinkingPart(pb::InferenceThinkingStreamPart {
            text: text.into(),
            ..Default::default()
        })),
        ..Default::default()
    }
}

fn tool_call_part(
    call_id: &str,
    name: &str,
    args: &str,
    is_complete: bool,
    index: Option<usize>,
) -> pb::InferenceStreamResponse {
    pb::InferenceStreamResponse {
        response: Some(Response::ToolCallPart(pb::InferenceToolCallStreamPart {
            tool_call_id: call_id.into(),
            tool_name: name.into(),
            args: args.into(),
            is_complete,
            tool_index: index.and_then(|value| i32::try_from(value).ok()),
            ..Default::default()
        })),
        ..Default::default()
    }
}

fn to_i32(value: u64) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn estimate_tokens(text: &str) -> i64 {
    (text.chars().count() / 4).max(1) as i64
}

#[cfg(test)]
mod tests {
    use super::is_context_overflow;

    #[test]
    fn context_overflow_classifier_matches_input_token_limit_messages() {
        for message in [
            "Prompt is too long: 250000 tokens > 200000 maximum",
            "context window exceeded",
            "model_context_window_exceeded",
            "context_length_exceeded",
            "This model's maximum context length is 128000 tokens",
            "CONTEXT_LENGTH_EXCEEDED",
        ] {
            assert!(is_context_overflow(message), "must classify {message:?}");
        }
    }

    #[test]
    fn context_overflow_classifier_ignores_unrelated_provider_errors() {
        for message in [
            "429 Too Many Requests",
            "invalid api key",
            "upstream returned 500",
            "connection reset by peer",
        ] {
            assert!(
                !is_context_overflow(message),
                "must not classify {message:?}"
            );
        }
    }
}
