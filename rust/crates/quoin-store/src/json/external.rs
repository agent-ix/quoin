// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Reading JSON text into a [`serde_json::Value`] whose zero has no sign.
//!
//! With `serde_json/arbitrary_precision`, which the shipped binary has on, a
//! `Value` keeps the integer text `-0`. Such a number answers `None` to
//! `as_u64`, is refused as an unsigned field by `from_value`, and is unequal to
//! `0`. A caller that reads any of those as "absent" or "different" then gives
//! another answer for the same number. JSON gives `-0` and `0` one value and
//! both canonical writers spell it `0`, so the sign is dropped where the text
//! is read.

use serde_json::Value;

/// Parse JSON text into a value in which the integer `-0` is `0`.
///
/// Use this instead of `serde_json::from_slice::<Value>` when the text comes
/// from outside the process and the value is then read by `as_u64`, by
/// `from_value` with its error dropped, or by equality.
///
/// # Errors
///
/// Whatever `serde_json` refuses.
pub fn parse_external(text: &[u8]) -> serde_json::Result<Value> {
    let mut value = serde_json::from_slice(text)?;
    drop_zero_sign(&mut value);
    Ok(value)
}

/// Replace every integer `-0` in `value` by `0`. A float such as `-0.0` or
/// `0.0` is left as it is: it was never an unsigned integer.
pub fn drop_zero_sign(value: &mut Value) {
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        match value {
            Value::Number(number) if number.as_i64() == Some(0) => *number = 0.into(),
            Value::Array(items) => pending.extend(items),
            Value::Object(members) => pending.extend(members.values_mut()),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_external;
    use ix_trace_rs::trace;
    use serde_json::{Value, json};

    #[trace("FR-100-AC-10")]
    #[test]
    fn an_integer_zero_loses_its_sign_at_every_depth_and_nothing_else_changes()
    -> serde_json::Result<()> {
        let text = br#"{"a":-0,"b":[-0,{"c":-0}],"d":-0.0,"e":0.0,"f":-1,"g":"-0"}"#;
        let value = parse_external(text)?;
        assert_eq!(value.get("a"), Some(&json!(0)));
        assert_eq!(value.get("a").and_then(Value::as_u64), Some(0));
        assert_eq!(value.get("b"), Some(&json!([0, {"c": 0}])));
        assert_eq!(value.get("d").and_then(Value::as_u64), None);
        assert_eq!(value.get("e").and_then(Value::as_u64), None);
        assert_eq!(value.get("f"), Some(&json!(-1)));
        assert_eq!(value.get("g"), Some(&json!("-0")));
        Ok(())
    }
}
