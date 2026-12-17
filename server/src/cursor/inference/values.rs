//! Converts between protobuf Struct/Value and serde_json values for inference mapping.

use prost_types::value::Kind;
use serde_json::{Map, Number, Value};

pub(super) fn json_value(value: &prost_types::Value) -> Value {
    match value.kind.as_ref() {
        None | Some(Kind::NullValue(_)) => Value::Null,
        Some(Kind::NumberValue(number)) => Number::from_f64(*number)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        Some(Kind::StringValue(text)) => Value::String(text.clone()),
        Some(Kind::BoolValue(value)) => Value::Bool(*value),
        Some(Kind::StructValue(value)) => json_struct(value),
        Some(Kind::ListValue(value)) => Value::Array(value.values.iter().map(json_value).collect()),
    }
}

pub(super) fn json_struct(value: &prost_types::Struct) -> Value {
    Value::Object(
        value
            .fields
            .iter()
            .map(|(key, value)| (key.clone(), json_value(value)))
            .collect(),
    )
}

pub(super) fn prost_value(value: &Value) -> prost_types::Value {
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

pub(super) fn prost_struct(fields: &Map<String, Value>) -> prost_types::Struct {
    prost_types::Struct {
        fields: fields
            .iter()
            .map(|(key, value)| (key.clone(), prost_value(value)))
            .collect(),
    }
}

pub(super) fn prost_struct_from_value(value: &Value) -> Option<prost_types::Struct> {
    value.as_object().map(prost_struct)
}
