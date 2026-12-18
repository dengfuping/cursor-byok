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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn json_and_prost_values_round_trip_every_kind() {
        let original = json!({
            "bool": true,
            "number": 1.25,
            "string": "text",
            "null": null,
            "array": [1.5, "nested", null, {"flag": false}],
            "object": {"child": {"name": "value"}}
        });
        assert_eq!(json_value(&prost_value(&original)), original);

        let struct_value = prost_struct_from_value(&original).unwrap();
        assert_eq!(
            json_value(&prost_types::Value {
                kind: Some(Kind::StructValue(struct_value)),
            }),
            original
        );
        assert!(prost_struct_from_value(&json!([1, 2])).is_none());
    }

    #[test]
    fn json_value_normalizes_missing_null_and_non_finite_kinds() {
        assert_eq!(json_value(&prost_types::Value::default()), Value::Null);
        assert_eq!(
            json_value(&prost_types::Value {
                kind: Some(Kind::NullValue(0)),
            }),
            Value::Null
        );
        assert_eq!(
            json_value(&prost_types::Value {
                kind: Some(Kind::NumberValue(f64::NAN)),
            }),
            Value::Null
        );
        assert_eq!(
            json_value(&prost_types::Value {
                kind: Some(Kind::ListValue(prost_types::ListValue {
                    values: vec![
                        prost_types::Value {
                            kind: Some(Kind::BoolValue(true)),
                        },
                        prost_types::Value {
                            kind: Some(Kind::StringValue("s".into())),
                        },
                    ],
                })),
            }),
            json!([true, "s"])
        );
    }
}
