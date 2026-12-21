//! Compiles non-interrupting runtime information into append-only Messages.
use std::collections::BTreeMap;

use crate::{cursor::protocol::proto::agent::v1 as pb, Error, Result};

pub(super) const FOLLOW_UP: &str = concat!(
    "Perform any necessary follow-up actions in response to the subagent completion above. ",
    "If no follow-up work is needed, no further action is required. ",
    "If you mention an agent or subagent in your response, link it with the `[Name](id)` ",
    "Don't use generic label such as `[agent]`, `[worker]`, or `[subagent]`. ",
    "For cloud subagents, when the agent has edited code, link to `[Review](bc-id#changes)`, ",
    "or, if you know the exact added and deleted line counts, `[Review +A −D](bc-id#changes)`, ",
    "replacing A and D with those counts. Never write A or D literally. ",
    "Use `[Try Live](bc-id#desktop)` only when the agent used computer use. ",
    "Don't repeat the same confirmation every time."
);

pub(super) const SHELL_FOLLOW_UP: &str = concat!(
    "Briefly inform the user about the task result and perform any follow-up actions (if needed). ",
    "If there's no follow-ups needed, don't explicitly say that."
);

#[derive(Debug)]
pub(super) struct Projection {
    pub context: String,
    pub turn_user: pb::UserMessage,
}

pub(super) fn project(
    action: &pb::BackgroundTaskCompletionAction,
    mode: i32,
) -> Result<Projection> {
    if action.completions.is_empty() {
        return Err(Error::Protocol(
            "background task completion action contains no completion".into(),
        ));
    }

    let mut completions = BTreeMap::new();
    let mut has_shell = false;
    let mut has_subagent = false;
    for completion in &action.completions {
        let kind = pb::BackgroundTaskKind::try_from(completion.kind).map_err(|_| {
            Error::Protocol(format!("unknown background task kind: {}", completion.kind))
        })?;
        if kind == pb::BackgroundTaskKind::Unspecified {
            return Err(Error::Protocol(format!(
                "background task completion has invalid kind: {}",
                kind.as_str_name()
            )));
        }
        let reason =
            pb::BackgroundTaskCompletionReason::try_from(completion.reason).map_err(|_| {
                Error::Protocol(format!(
                    "unknown background task completion reason: {}",
                    completion.reason
                ))
            })?;
        if completion.task_id.is_empty() || completion.title.is_empty() {
            return Err(Error::Protocol(
                "background task completion requires task_id and title".into(),
            ));
        }
        let agent_id = match kind {
            pb::BackgroundTaskKind::Shell => {
                has_shell = true;
                None
            }
            pb::BackgroundTaskKind::Subagent => {
                has_subagent = true;
                Some(
                    completion
                        .subagent_id
                        .as_deref()
                        .filter(|id| !id.is_empty())
                        .ok_or_else(|| {
                            Error::Protocol(
                                "background subagent completion has no subagent_id".into(),
                            )
                        })?,
                )
            }
            pb::BackgroundTaskKind::Unspecified => unreachable!(),
        };
        let tool_call_id = completion
            .tool_call_id
            .as_deref()
            .filter(|id| !id.is_empty())
            .ok_or_else(|| {
                Error::Protocol("background task completion has no tool_call_id".into())
            })?;
        let task_identity = agent_id.unwrap_or(&completion.task_id);
        let identity = if reason == pb::BackgroundTaskCompletionReason::TaskFinished {
            format!("{}:{task_identity}:{tool_call_id}", kind.as_str_name())
        } else {
            // Progress and worker notifications can share a subagent id and
            // tool call with the completion. Their task ids identify the
            // individual notification.
            format!(
                "{}:{}:{tool_call_id}:{}",
                kind.as_str_name(),
                completion.task_id,
                reason.as_str_name()
            )
        };
        let context = completion_context(completion, kind, agent_id, reason)?;
        if completions
            .insert(identity.clone(), (completion, context))
            .is_some()
        {
            return Err(Error::Protocol(format!(
                "duplicate background task completion: {identity}"
            )));
        }
    }

    let (first, _) = completions.values().next().ok_or_else(|| {
        Error::Protocol("background task completion action contains no completion".into())
    })?;
    let text = match (has_shell, has_subagent) {
        (true, false) => SHELL_FOLLOW_UP.into(),
        (false, true) => FOLLOW_UP.into(),
        (true, true) => format!("{SHELL_FOLLOW_UP}\n\n{FOLLOW_UP}"),
        (false, false) => unreachable!(),
    };
    Ok(Projection {
        context: completions
            .values()
            .map(|(_, context)| context.as_str())
            .collect::<Vec<_>>()
            .join("\n\n"),
        turn_user: pb::UserMessage {
            text,
            message_id: format!(
                "background-completed:{}",
                completions.keys().cloned().collect::<Vec<_>>().join(":")
            ),
            mode,
            is_simulated_msg: Some(true),
            simulated_msg_reason: Some(pb::SimulatedMsgReason::BackgroundTaskCompletion as i32),
            simulated_message_metadata: Some(pb::user_message::SimulatedMessageMetadata {
                title: Some(first.title.clone()),
                task_id: Some(first.task_id.clone()),
                ..Default::default()
            }),
            ..Default::default()
        },
    })
}

fn status(completion: &pb::BackgroundTaskCompletion) -> Result<pb::BackgroundTaskStatus> {
    let status = pb::BackgroundTaskStatus::try_from(completion.status).map_err(|_| {
        Error::Protocol(format!(
            "unknown background task status: {}",
            completion.status
        ))
    })?;
    if status == pb::BackgroundTaskStatus::Unspecified {
        return Err(Error::Protocol(
            "background task completion has unspecified status".into(),
        ));
    }
    Ok(status)
}

fn completion_context(
    completion: &pb::BackgroundTaskCompletion,
    kind: pb::BackgroundTaskKind,
    agent_id: Option<&str>,
    reason: pb::BackgroundTaskCompletionReason,
) -> Result<String> {
    let status = status(completion)?;
    let mut fields = vec![
        format!(
            "kind: {}",
            match kind {
                pb::BackgroundTaskKind::Shell => "shell",
                pb::BackgroundTaskKind::Subagent => "subagent",
                pb::BackgroundTaskKind::Unspecified => unreachable!(),
            }
        ),
        format!("status: {}", status_name(status)),
    ];
    if let Some(reason) = reason_name(reason) {
        fields.push(format!("reason: {reason}"));
    }
    fields.push(format!("task_id: {}", completion.task_id));
    fields.push(format!("title: {}", completion.title));
    optional_field(
        &mut fields,
        "tool_call_id",
        completion.tool_call_id.as_deref(),
    );
    optional_field(&mut fields, "agent_id", agent_id);
    optional_field(&mut fields, "detail", completion.detail.as_deref());
    optional_field(
        &mut fields,
        "output_path",
        completion.output_path.as_deref(),
    );
    optional_field(&mut fields, "thread_id", completion.thread_id.as_deref());
    Ok(format!(
        "<system_notification>\n{}\n\n<task>\n{}\n</task>\n</system_notification>",
        notification_heading(reason),
        fields.join("\n")
    ))
}

fn notification_heading(reason: pb::BackgroundTaskCompletionReason) -> &'static str {
    use pb::BackgroundTaskCompletionReason as Reason;
    match reason {
        Reason::TaskProgress => {
            "The following task has notified. If you were already aware, ignore this notification and do not restate prior responses."
        }
        Reason::WorkerMessage => {
            "The following worker agent sent you a message. Its turn may still be running — this is not a completion."
        }
        Reason::WorkerNeedsAttention => {
            "The following worker agent is paused waiting for the user to respond. Its turn is paused, not finished — this is not a completion."
        }
        Reason::ProjectSessionMessage => {
            "The following message is from a teammate's agent in this Project. It is not a completion."
        }
        _ => {
            "The following task has finished. If you were already aware, ignore this notification and do not restate prior responses."
        }
    }
}

fn reason_name(reason: pb::BackgroundTaskCompletionReason) -> Option<&'static str> {
    use pb::BackgroundTaskCompletionReason as Reason;
    match reason {
        Reason::WorkerReparented => Some("worker_reparented"),
        Reason::WorkerMessage => Some("worker_message"),
        Reason::WorkerNeedsAttention => Some("worker_needs_attention"),
        Reason::ProjectSessionMessage => Some("project_session_message"),
        _ => None,
    }
}

fn optional_field(fields: &mut Vec<String>, name: &str, value: Option<&str>) {
    if let Some(value) = value.filter(|value| !value.is_empty()) {
        fields.push(format!("{name}: {value}"));
    }
}

fn status_name(status: pb::BackgroundTaskStatus) -> &'static str {
    match status {
        pb::BackgroundTaskStatus::Success => "success",
        pb::BackgroundTaskStatus::Error => "error",
        pb::BackgroundTaskStatus::Aborted => "aborted",
        pb::BackgroundTaskStatus::Unspecified => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn completion(reason: pb::BackgroundTaskCompletionReason) -> pb::BackgroundTaskCompletion {
        pb::BackgroundTaskCompletion {
            task_id: "child:task_progress:1".into(),
            kind: pb::BackgroundTaskKind::Subagent as i32,
            status: pb::BackgroundTaskStatus::Success as i32,
            title: "Inspect protocol".into(),
            detail: Some("still working".into()),
            reason: reason as i32,
            subagent_id: Some("child".into()),
            tool_call_id: Some("task-call".into()),
            ..Default::default()
        }
    }

    fn project_one(reason: pb::BackgroundTaskCompletionReason) -> Projection {
        project(
            &pb::BackgroundTaskCompletionAction {
                completions: vec![completion(reason)],
            },
            pb::AgentMode::Agent as i32,
        )
        .unwrap()
    }

    #[test]
    fn progress_notifications_are_delivered_as_notifications() {
        let projection = project_one(pb::BackgroundTaskCompletionReason::TaskProgress);
        assert!(projection
            .context
            .contains("The following task has notified."));
        assert!(projection.context.contains("detail: still working"));
        assert_eq!(projection.turn_user.text, FOLLOW_UP);
        assert!(projection
            .turn_user
            .message_id
            .ends_with("BACKGROUND_TASK_COMPLETION_REASON_TASK_PROGRESS"));
    }

    #[test]
    fn worker_notifications_keep_their_reason() {
        let projection = project_one(pb::BackgroundTaskCompletionReason::WorkerMessage);
        assert!(projection.context.contains("reason: worker_message"));
        assert!(projection
            .context
            .contains("The following worker agent sent you a message."));
    }

    #[test]
    fn progress_and_finished_completions_in_one_batch_do_not_collide() {
        let mut finished = completion(pb::BackgroundTaskCompletionReason::TaskFinished);
        finished.task_id = "child".into();
        let projection = project(
            &pb::BackgroundTaskCompletionAction {
                completions: vec![
                    completion(pb::BackgroundTaskCompletionReason::TaskProgress),
                    finished,
                ],
            },
            pb::AgentMode::Agent as i32,
        )
        .unwrap();
        assert!(projection
            .context
            .contains("The following task has notified."));
        assert!(projection
            .context
            .contains("The following task has finished."));
    }
}
