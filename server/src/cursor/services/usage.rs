//! Builds Cursor usage and context breakdown data.
use std::collections::HashSet;

use crate::{
    cursor::protocol::proto::agent::v1 as pb,
    model::{CanonicalMessage, ContentPart, MessageContent, Origin, ToolDefinition},
    Result,
};

const CATEGORIES: [(&str, &str); 8] = [
    ("system_prompt", "System prompt"),
    ("tools", "Tool definitions"),
    ("rules", "Rules"),
    ("skills", "Skills"),
    ("mcp", "MCP & dynamic tools"),
    ("subagents", "Subagent definitions"),
    ("summarized_conversation", "Summarized conversation"),
    ("conversation", "Conversation"),
];

const SYSTEM: usize = 0;
const TOOLS: usize = 1;
const RULES: usize = 2;
const SKILLS: usize = 3;
const MCP: usize = 4;
const SUBAGENTS: usize = 5;
const SUMMARY: usize = 6;
const CONVERSATION: usize = 7;

#[derive(Clone, Copy, Default)]
struct Measure {
    characters: u64,
    token_units: u64,
}

impl Measure {
    fn add(&mut self, text: &str) {
        self.characters += text.encode_utf16().count() as u64;
        let mut units = 0_u64;
        for character in text.chars() {
            let width = character.len_utf16() as u64;
            units += if character.is_ascii() {
                width * 273
            } else {
                width * 550
            };
        }
        self.token_units += units;
    }

    fn estimated_tokens(self) -> u64 {
        self.token_units.div_ceil(1_000)
    }
}

pub(crate) fn breakdown(
    used_tokens: u32,
    max_tokens: u32,
    baseline: Option<&pb::PromptTokenBreakdownSnapshot>,
    instructions: &str,
    tools: &[ToolDefinition],
    dynamic_tools: &HashSet<String>,
    messages: &[CanonicalMessage],
) -> Result<pb::PromptTokenBreakdownSnapshot> {
    let mut measures = [Measure::default(); 8];
    measures[SYSTEM].add(instructions);
    for tool in tools {
        let encoded = serde_json::to_string(tool)?;
        if dynamic_tools.contains(&tool.name) {
            measures[MCP].add(&encoded);
        } else {
            measures[TOOLS].add(&encoded);
        }
    }
    for message in messages {
        measure_message(message, &mut measures)?;
    }

    let mut estimates = [0_u64; 8];
    for index in 0..CONVERSATION {
        estimates[index] = measures[index].estimated_tokens();
    }
    if measures[SUMMARY].characters != 0 {
        estimates[SUMMARY] = measures[SUMMARY].estimated_tokens();
    } else if let Some(summary) = baseline.and_then(|snapshot| {
        snapshot
            .categories
            .iter()
            .find(|category| category.id == CATEGORIES[SUMMARY].0)
    }) {
        measures[SUMMARY].characters = summary.character_count.unwrap_or(0) as u64;
        estimates[SUMMARY] = summary.estimated_tokens as u64;
    }
    let categorized_tokens = used_tokens as u64;
    fit_special_estimates(&mut estimates, categorized_tokens);
    estimates[CONVERSATION] =
        categorized_tokens.saturating_sub(estimates[..CONVERSATION].iter().sum::<u64>());

    let categories = CATEGORIES
        .iter()
        .enumerate()
        .map(|(index, (id, label))| pb::PromptTokenBreakdownCategory {
            id: (*id).into(),
            label: (*label).into(),
            estimated_tokens: estimates[index].min(u32::MAX as u64) as u32,
            character_count: (measures[index].characters != 0)
                .then_some(measures[index].characters.min(u32::MAX as u64) as u32),
        })
        .collect::<Vec<_>>();
    Ok(pb::PromptTokenBreakdownSnapshot {
        total_used_tokens: used_tokens,
        max_tokens,
        categories,
    })
}

fn measure_message(message: &CanonicalMessage, measures: &mut [Measure; 8]) -> Result<()> {
    match &message.content {
        MessageContent::Parts { parts } => {
            for part in parts {
                if let ContentPart::Text { text } = part {
                    if message.origin == Origin::Runtime || is_request_context(message) {
                        measure_runtime(text, measures);
                    } else {
                        measures[CONVERSATION].add(text);
                    }
                }
            }
        }
        MessageContent::Assistant {
            text,
            thinking,
            tool_calls,
            ..
        } => {
            measures[CONVERSATION].add(text);
            measures[CONVERSATION].add(thinking);
            measures[CONVERSATION].add(&serde_json::to_string(tool_calls)?);
        }
        MessageContent::ToolResult(result) => {
            measures[CONVERSATION].add(&serde_json::to_string(result)?);
        }
    }
    Ok(())
}

/// Compiled request context keeps its stable `request-context:` id through
/// checkpoint hydration, while its `Origin` remains `Prompt`.
fn is_request_context(message: &CanonicalMessage) -> bool {
    message.origin == Origin::Prompt && message.message_id.starts_with("request-context:")
}

fn measure_runtime(text: &str, measures: &mut [Measure; 8]) {
    let mut ranges = Vec::new();
    collect_ranges(text, "rules", RULES, &mut ranges);
    collect_ranges(text, "rule", RULES, &mut ranges);
    collect_ranges(text, "agent_skills", SKILLS, &mut ranges);
    collect_ranges(text, "skill", SKILLS, &mut ranges);
    collect_ranges(text, "subagents", SUBAGENTS, &mut ranges);
    collect_ranges(text, "mcp_meta_tools", MCP, &mut ranges);
    collect_ranges(text, "mcp_instructions", MCP, &mut ranges);
    collect_ranges(text, "conversation_summary", SUMMARY, &mut ranges);
    ranges.sort_by_key(|range| range.0);

    let mut cursor = 0;
    for (start, end, category) in ranges {
        if start < cursor {
            continue;
        }
        measures[CONVERSATION].add(&text[cursor..start]);
        measures[category].add(&text[start..end]);
        cursor = end;
    }
    measures[CONVERSATION].add(&text[cursor..]);
}

fn collect_ranges(text: &str, tag: &str, category: usize, output: &mut Vec<(usize, usize, usize)>) {
    let opening = format!("<{tag}");
    let closing = format!("</{tag}>");
    let mut cursor = 0;
    while let Some(relative_start) = text[cursor..].find(&opening) {
        let start = cursor + relative_start;
        let Some(open_end) = text[start..].find('>').map(|offset| start + offset + 1) else {
            break;
        };
        let Some(relative_end) = text[open_end..].find(&closing) else {
            break;
        };
        let end = open_end + relative_end + closing.len();
        output.push((start, end, category));
        cursor = end;
    }
}

fn fit_special_estimates(estimates: &mut [u64; 8], total: u64) {
    let special_total = estimates[..CONVERSATION].iter().sum::<u64>();
    if special_total <= total || special_total == 0 {
        return;
    }
    let original = *estimates;
    let mut assigned = 0;
    for index in 0..CONVERSATION {
        estimates[index] = original[index].saturating_mul(total) / special_total;
        assigned += estimates[index];
    }
    let mut remainder = total - assigned;
    let mut order = (0..CONVERSATION).collect::<Vec<_>>();
    order.sort_by_key(|index| {
        std::cmp::Reverse(original[*index].saturating_mul(total) % special_total)
    });
    for index in order {
        if remainder == 0 {
            break;
        }
        estimates[index] += 1;
        remainder -= 1;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::model::Role;

    fn category_tokens(snapshot: &pb::PromptTokenBreakdownSnapshot, id: &str) -> u32 {
        snapshot
            .categories
            .iter()
            .find(|category| category.id == id)
            .map_or(0, |category| category.estimated_tokens)
    }

    fn classified(context: &str) -> pb::PromptTokenBreakdownSnapshot {
        let message = CanonicalMessage::text(
            "request-context:cursor:user:message:digest",
            Role::User,
            Origin::Prompt,
            context,
        );
        breakdown(
            100_000,
            1_000_000,
            None,
            "system prompt",
            &[],
            &HashSet::new(),
            &[message],
        )
        .unwrap()
    }

    #[test]
    fn request_context_sections_are_classified_instead_of_counted_as_conversation() {
        let snapshot = classified(
            "<user_info>env</user_info>\n<rules>\nrule text\n</rules>\n\
             <agent_skills>\n<agent_skill>skill text</agent_skill>\n</agent_skills>\n\
             <subagents>\n<subagent>agent text</subagent>\n</subagents>\n\
             <mcp_meta_tools>\nmcp metadata\n</mcp_meta_tools>\n\
             <mcp_instructions>\nmcp instructions\n</mcp_instructions>",
        );

        for id in ["rules", "skills", "subagents", "mcp"] {
            assert!(
                category_tokens(&snapshot, id) > 0,
                "{id} should be classified"
            );
        }
        assert_eq!(snapshot.categories.len(), 8);
        assert!(snapshot
            .categories
            .iter()
            .all(|category| category.id != "leookun"));
        let sum = snapshot
            .categories
            .iter()
            .map(|category| category.estimated_tokens as u64)
            .sum::<u64>();
        assert_eq!(sum, snapshot.total_used_tokens as u64);
    }

    #[test]
    fn user_authored_lookalike_tags_stay_in_conversation() {
        let message = CanonicalMessage::text(
            "user:message",
            Role::User,
            Origin::User,
            "<rules>not request context</rules>",
        );
        let snapshot = breakdown(
            100_000,
            1_000_000,
            None,
            "system prompt",
            &[],
            &HashSet::new(),
            &[message],
        )
        .unwrap();

        assert_eq!(category_tokens(&snapshot, "rules"), 0);
        assert!(category_tokens(&snapshot, "conversation") > 0);
    }

    #[test]
    fn runtime_conversation_summary_is_still_classified() {
        let message = CanonicalMessage::text(
            "runtime:summary:test",
            Role::User,
            Origin::Runtime,
            "<conversation_summary>summary text</conversation_summary>",
        );
        let snapshot = breakdown(
            100_000,
            1_000_000,
            None,
            "system prompt",
            &[],
            &HashSet::new(),
            &[message],
        )
        .unwrap();

        assert!(category_tokens(&snapshot, "summarized_conversation") > 0);
    }
}
