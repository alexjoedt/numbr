//! Evaluation engine of numbr, a natural-language calculator.
//!
//! This crate turns one line of calculator input into a [`Value`]. It has no GUI
//! dependencies; `numbr-ui` drives it line by line and `numbr-app` wires the two together.
//!
//! [`Engine`] is the entry point. [`Engine::evaluate`] returns a `Result<Value, EvalError>`,
//! [`Engine::evaluate_line`] records the result for `lineN` references and turns errors into
//! displayable values. Variables and line results live in a [`Scope`], which can be
//! snapshotted and restored for incremental evaluation. The expression language is
//! described in `docs/grammar.md`.
//!
//! ```
//! use numbr_core::{Engine, Value};
//!
//! let mut engine = Engine::new();
//! assert_eq!(engine.evaluate("2 + 3").unwrap(), Value::Integer(5));
//! assert_eq!(engine.evaluate("price = 42; price * 3").unwrap(), Value::Integer(126));
//! assert_eq!(engine.evaluate("0xFF in binary").unwrap().to_string(), "0b11111111");
//! assert_eq!(engine.evaluate("255 as int8").unwrap(), Value::Integer(-1));
//! ```
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub(crate) mod builtin;
/// The [`Engine`] entry point and comment stripping.
pub mod engine;
/// Error types returned by evaluation and function calls.
pub mod error;
/// The [`functions::FunctionProvider`] trait for pluggable function sets.
pub mod functions;
pub(crate) mod interpreter;
pub(crate) mod lexer;
pub(crate) mod modbus;
pub(crate) mod parser;
/// Variables and per-line results of one evaluation session.
pub mod scope;
pub(crate) mod units;
/// The [`Value`] type returned by evaluation.
pub mod value;

pub use builtin::BuiltinFunctions;
pub use engine::{strip_comment, Engine};
pub use error::{EvalError, FuncError};
pub use modbus::ModbusFunctions;
pub use parser::DecimalSeparator;
pub use scope::Scope;
pub use value::Value;

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::prelude::ToPrimitive;
    use rust_decimal::Decimal;
    use std::str::FromStr;

    fn eval(input: &str) -> Value {
        Engine::new().evaluate(input).expect("evaluation failed")
    }

    fn eval_line(engine: &mut Engine, input: &str) -> Value {
        engine.evaluate_line(input)
    }

    // ── Basic arithmetic ──────────────────────────────────────────────────

    #[test]
    fn test_integer_add() {
        assert_eq!(eval("2 + 3"), Value::Integer(5));
    }

    #[test]
    fn test_integer_sub() {
        assert_eq!(eval("10 - 4"), Value::Integer(6));
    }

    #[test]
    fn test_integer_mul() {
        assert_eq!(eval("6 * 7"), Value::Integer(42));
    }

    #[test]
    fn test_integer_div() {
        assert_eq!(eval("10 / 2"), Value::Integer(5));
    }

    #[test]
    fn test_integer_div_inexact_is_float() {
        assert_eq!(eval("22 / 5"), Value::Float(4.4));
        assert_eq!(eval("-7 / 2"), Value::Float(-3.5));
        assert_eq!(eval("(22 / 5) * 5"), Value::Float(22.0));
    }

    #[test]
    fn test_float_arithmetic() {
        assert_eq!(eval("1.5 + 2.5"), Value::Float(4.0));
    }

    #[test]
    fn test_power() {
        assert_eq!(eval("2 ** 10"), Value::Integer(1024));
    }

    #[test]
    fn test_modulo() {
        assert_eq!(eval("10 mod 3"), Value::Integer(1));
    }

    #[test]
    fn test_unary_neg() {
        assert_eq!(eval("-5"), Value::Integer(-5));
    }

    #[test]
    fn test_operator_precedence() {
        assert_eq!(eval("2 + 3 * 4"), Value::Integer(14));
    }

    #[test]
    fn test_parentheses() {
        assert_eq!(eval("(2 + 3) * 4"), Value::Integer(20));
    }

    #[test]
    fn test_division_by_zero() {
        let result = Engine::new().evaluate("1 / 0");
        assert!(matches!(result, Err(EvalError::DivisionByZero)));
    }

    // ── Variables ─────────────────────────────────────────────────────────

    #[test]
    fn test_variable_assignment_and_reference() {
        let mut e = Engine::new();
        eval_line(&mut e, "price = 42");
        let result = eval_line(&mut e, "price * 3");
        assert_eq!(result, Value::Integer(126));
    }

    #[test]
    fn test_semicolon_sequence() {
        assert_eq!(eval("price = 42; price * 3"), Value::Integer(126));
    }

    // ── Line references ───────────────────────────────────────────────────

    #[test]
    fn test_line_reference() {
        let mut e = Engine::new();
        eval_line(&mut e, "100");
        let result = eval_line(&mut e, "line1 + 10");
        assert_eq!(result, Value::Integer(110));
    }

    // ── Constants ─────────────────────────────────────────────────────────

    #[test]
    fn test_pi_constant() {
        let v = eval("pi");
        assert!(matches!(v, Value::Float(f) if (f - std::f64::consts::PI).abs() < 1e-12));
    }

    // ── Decimal separator ─────────────────────────────────────────────────

    fn eval_comma(input: &str) -> Value {
        Engine::new()
            .with_decimal_separator(DecimalSeparator::Comma)
            .evaluate(input)
            .expect("evaluation failed")
    }

    #[test]
    fn test_point_separator_is_default() {
        assert_eq!(eval("22.5 + 1"), Value::Float(23.5));
        assert_eq!(
            eval("modbus::int32(0,1)"),
            Value::Integer(1),
            "input: modbus::int32(0,1) splits into two arguments"
        );
        assert!(
            Engine::new().evaluate("22,5").is_err(),
            "`22,5` is not a number when `.` is the decimal separator"
        );
        assert!(
            Engine::new().evaluate("abs(-1,5)").is_err(),
            "`abs(-1,5)` passes two arguments when `.` is the decimal separator"
        );
    }

    #[test]
    fn test_comma_separator_reads_comma_floats() {
        assert_eq!(eval_comma("22,5 + 1"), Value::Float(23.5));
        assert_eq!(eval_comma("1_000,25"), Value::Float(1000.25));
        assert_eq!(eval_comma("1,5e2"), Value::Float(150.0));
        assert_eq!(
            eval_comma("abs(-1,5)"),
            Value::Float(1.5),
            "input: abs(-1,5)"
        );
    }

    #[test]
    fn test_comma_separator_keeps_point_and_spaced_arguments() {
        assert_eq!(eval_comma("22.5 + 1"), Value::Float(23.5));
        assert_eq!(
            eval_comma("modbus::int32(0, 1)"),
            Value::Integer(1),
            "input: modbus::int32(0, 1)"
        );
        assert_eq!(
            eval_comma("modbus::int32(0, 1) + 0,5"),
            Value::Float(1.5),
            "input: modbus::int32(0, 1) + 0,5"
        );
    }

    // ── Percentages ───────────────────────────────────────────────────────

    #[test]
    fn test_percent_of() {
        // 5% of 200 = 10
        let v = eval("5% of 200");
        // 5% → 0.05 (Decimal); 0.05 * 200 = 10
        assert!(matches!(&v, Value::Decimal(d) if *d == Decimal::from_str("10").unwrap()));
    }

    #[test]
    fn test_standalone_percent() {
        let v = eval("20%");
        assert!(matches!(&v, Value::Decimal(d) if *d == Decimal::from_str("0.20").unwrap()));
    }

    // ── Number systems ────────────────────────────────────────────────────

    #[test]
    fn test_hex_literal() {
        assert_eq!(eval("0xFF"), Value::Integer(255));
    }

    #[test]
    fn test_binary_literal() {
        assert_eq!(eval("0b1010"), Value::Integer(10));
    }

    #[test]
    fn test_octal_literal() {
        assert_eq!(eval("0o17"), Value::Integer(15));
    }

    #[test]
    fn test_convert_to_hex() {
        let v = eval("255 in hex");
        assert_eq!(v, Value::Str("0xFF".to_owned()));
    }

    #[test]
    fn test_convert_to_binary() {
        let v = eval("0xFF in binary");
        assert_eq!(v, Value::Str("0b11111111".to_owned()));
    }

    // ── Scientific notation ───────────────────────────────────────────────

    #[test]
    fn test_scientific_notation_without_fraction() {
        assert_eq!(eval("1e30"), Value::Float(1e30));
    }

    #[test]
    fn test_scientific_notation_negative_exponent() {
        assert_eq!(eval("1e-3"), Value::Float(0.001));
    }

    #[test]
    fn test_scientific_notation_uppercase_and_plus() {
        assert_eq!(eval("2E10"), Value::Float(2e10));
        assert_eq!(eval("1e+3"), Value::Float(1000.0));
    }

    #[test]
    fn test_scientific_notation_with_fraction_still_works() {
        assert_eq!(eval("1.5e3"), Value::Float(1500.0));
    }

    #[test]
    fn test_plain_integer_still_lexes_as_integer() {
        assert_eq!(eval("30"), Value::Integer(30));
        assert_eq!(eval("2 + 3"), Value::Integer(5));
    }

    #[test]
    fn test_e_constant_still_works() {
        assert!(matches!(eval("e"), Value::Float(f) if (f - std::f64::consts::E).abs() < 1e-12));
    }

    #[test]
    fn test_space_before_exponent_is_a_parse_error() {
        // "1 e30" is DecInt(1) followed by the unknown identifier "e30";
        // whitespace stays significant rather than collapsing into 1e30.
        let result = Engine::new().evaluate("1 e30");
        assert!(matches!(result, Err(EvalError::ParseError { .. })));
    }

    #[test]
    fn test_scientific_notation_composes_with_units() {
        let v = eval("1e10 km in m");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "m");
                let f = amount.to_f64().unwrap();
                assert!((f - 1e13).abs() < 1.0, "expected 1e13, got {f}");
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    #[test]
    fn test_unit_amount_beyond_decimal_range_errors_cleanly() {
        // Value::Unit stores amounts as rust_decimal::Decimal (max ~7.9e28),
        // so 1e30 km cannot be represented. Same error as "1.0e30 km in m".
        let result = Engine::new().evaluate("1e30 km in m");
        assert!(matches!(result, Err(EvalError::TypeError(_))));
    }

    #[test]
    fn test_scientific_notation_overflow_is_infinity() {
        // Consistent with ln(0) -> -inf: non-finite floats are tolerated.
        assert_eq!(eval("1e400"), Value::Float(f64::INFINITY));
    }

    // ── Bit operations ────────────────────────────────────────────────────

    #[test]
    fn test_bitwise_and() {
        assert_eq!(eval("0xF0 & 0x0F"), Value::Integer(0));
    }

    #[test]
    fn test_bitwise_or() {
        assert_eq!(eval("0xF0 | 0x0F"), Value::Integer(0xFF));
    }

    #[test]
    fn test_shift_left() {
        assert_eq!(eval("1 << 8"), Value::Integer(256));
    }

    #[test]
    fn test_shift_right() {
        assert_eq!(eval("0xFF00 >> 4"), Value::Integer(0x0FF0));
    }

    #[test]
    fn test_bit_not() {
        // ~0i128 = -1 (all bits set)
        assert_eq!(eval("~0"), Value::Integer(-1));
    }

    // ── Bit casts ─────────────────────────────────────────────────────────

    #[test]
    fn test_bit_cast_int8_overflow() {
        // 255 as int8 → -1
        assert_eq!(eval("255 as int8"), Value::Integer(-1));
    }

    #[test]
    fn test_bit_cast_int16() {
        assert_eq!(eval("0xFFFF as int16"), Value::Integer(-1));
    }

    #[test]
    fn test_bit_cast_uint8() {
        assert_eq!(eval("255 as uint8"), Value::Integer(255));
    }

    // ── Built-in functions ────────────────────────────────────────────────

    #[test]
    fn test_sqrt() {
        let v = eval("sqrt(4)");
        assert!(matches!(v, Value::Float(f) if (f - 2.0).abs() < 1e-10));
    }

    #[test]
    fn test_popcount() {
        assert_eq!(eval("popcount(0xFF)"), Value::Integer(8));
    }

    #[test]
    fn test_abs_negative() {
        assert_eq!(eval("abs(-5)"), Value::Integer(5));
    }

    // ── Table-driven tests ────────────────────────────────────────────────

    #[test]
    fn test_table_developer_conversions() {
        let cases = [
            ("0xFF as uint8", "255"),
            ("0xFF as int8", "-1"),
            ("0b1010 in hex", "0xA"),
            ("popcount(0xFF)", "8"),
            ("255 in binary", "0b11111111"),
        ];
        for (input, expected) in cases {
            let result = Engine::new().evaluate(input).expect("evaluation failed");
            assert_eq!(result.to_string(), expected, "input: {input}");
        }
    }

    // ── M2: Developer functions ───────────────────────────────────────────

    #[test]
    fn test_byteswap16() {
        // 0x1234 → 0x3412
        assert_eq!(eval("byteswap16(0x1234)"), Value::Integer(0x3412));
    }

    #[test]
    fn test_byteswap32() {
        // 0x12345678 → 0x78563412
        assert_eq!(eval("byteswap32(0x12345678)"), Value::Integer(0x78563412));
    }

    // ── M3: Unit conversions ──────────────────────────────────────────────

    #[test]
    fn test_unit_km_to_miles() {
        let v = eval("10 km in miles");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "miles");
                let f = amount.to_f64().unwrap();
                assert!(
                    (f - 6.21371).abs() < 0.001,
                    "expected ~6.21371 miles, got {f}"
                );
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    #[test]
    fn test_unit_kg_to_lbs() {
        let v = eval("1 kg in lbs");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "lbs");
                let f = amount.to_f64().unwrap();
                assert!(
                    (f - 2.20462).abs() < 0.001,
                    "expected ~2.20462 lbs, got {f}"
                );
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    #[test]
    fn test_temperature_celsius_to_fahrenheit() {
        let v = eval("30 celsius in fahrenheit");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "fahrenheit");
                let f = amount.to_f64().unwrap();
                assert!((f - 86.0).abs() < 0.001, "expected 86 fahrenheit, got {f}");
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    #[test]
    fn test_unit_gb_to_mb() {
        // KB/MB/GB/TB use SI decimal (1000-based)
        let v = eval("3.7 GB in MB");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "MB");
                let f = amount.to_f64().unwrap();
                assert!((f - 3700.0).abs() < 0.001, "expected 3700 MB, got {f}");
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    #[test]
    fn test_unit_mb_to_bytes_si() {
        let v = eval("1 MB in bytes");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "bytes");
                let f = amount.to_f64().unwrap();
                assert!(
                    (f - 1_000_000.0).abs() < 0.001,
                    "expected 1000000 bytes, got {f}"
                );
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    #[test]
    fn test_unit_mb_lowercase_alias() {
        // lowercase mb is an alias for MB (megabytes)
        let v = eval("1 mb in bytes");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "bytes");
                let f = amount.to_f64().unwrap();
                assert!(
                    (f - 1_000_000.0).abs() < 0.001,
                    "expected 1000000 bytes, got {f}"
                );
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    #[test]
    fn test_unit_mib_to_bytes_iec() {
        // MiB uses IEC binary (1024-based)
        let v = eval("1 MiB in bytes");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "bytes");
                let f = amount.to_f64().unwrap();
                assert!(
                    (f - 1_048_576.0).abs() < 0.001,
                    "expected 1048576 bytes, got {f}"
                );
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    #[test]
    fn test_unit_gib_to_mib_iec() {
        let v = eval("1 GiB in MiB");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "MiB");
                let f = amount.to_f64().unwrap();
                assert!((f - 1024.0).abs() < 0.001, "expected 1024 MiB, got {f}");
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    #[test]
    fn test_unit_pb_to_tb_si() {
        let v = eval("1 PB in TB");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "TB");
                let f = amount.to_f64().unwrap();
                assert!((f - 1000.0).abs() < 0.001, "expected 1000 TB, got {f}");
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    #[test]
    fn test_unit_mbit_to_kbit() {
        let v = eval("1 mbit in kbit");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "kbit");
                let f = amount.to_f64().unwrap();
                assert!((f - 1000.0).abs() < 0.001, "expected 1000 kbit, got {f}");
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    #[test]
    fn test_unit_cross_system_gib_to_mb() {
        // 1 GiB = 1073741824 B; in MB (1000-based) = 1073741824 / 1_000_000 = 1073.741824
        let v = eval("1 GiB in MB");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "MB");
                let f = amount.to_f64().unwrap();
                assert!(
                    (f - 1_073.741_824).abs() < 0.000_01,
                    "expected ~1073.741824 MB, got {f}"
                );
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    #[test]
    fn test_unit_weeks_to_days() {
        let v = eval("2 weeks in days");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "days");
                let f = amount.to_f64().unwrap();
                assert!((f - 14.0).abs() < 0.001, "expected 14 days, got {f}");
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    #[test]
    fn test_unit_float_literal_in_years() {
        // 0.1 in years should succeed the same way 1 in years does; the lexer
        // produces a Value::Float for the literal, not a Value::Decimal.
        let v = eval("0.1 in years");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "years");
                let f = amount.to_f64().unwrap();
                let expected = 0.1 * 86_400.0 / 31_557_600.0;
                assert!(
                    (f - expected).abs() < 0.000_01,
                    "expected ~{expected} years, got {f}"
                );
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    #[test]
    fn test_unit_float_literal_in_days_and_weeks() {
        let v = eval("0.5 in days");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "days");
                assert_eq!(amount.to_f64().unwrap(), 0.5);
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }

        let v = eval("2.5 in weeks");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "weeks");
                let f = amount.to_f64().unwrap();
                let expected = 2.5 * 86_400.0 / 604_800.0;
                assert!(
                    (f - expected).abs() < 0.000_01,
                    "expected ~{expected} weeks, got {f}"
                );
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    // ── M3: Date arithmetic ───────────────────────────────────────────────

    #[test]
    fn test_date_literal() {
        let v = eval("2026-07-04");
        let expected = chrono::NaiveDate::from_ymd_opt(2026, 7, 4).unwrap();
        assert_eq!(v, Value::Date(expected));
    }

    #[test]
    fn test_date_add_weeks() {
        let v = eval("2026-07-04 + 2 weeks");
        let expected = chrono::NaiveDate::from_ymd_opt(2026, 7, 18).unwrap();
        assert_eq!(
            v,
            Value::Date(expected),
            "2 weeks after 2026-07-04 should be 2026-07-18"
        );
    }

    #[test]
    fn test_date_add_days() {
        let v = eval("2026-07-04 + 90 days");
        let expected = chrono::NaiveDate::from_ymd_opt(2026, 10, 2).unwrap();
        assert_eq!(v, Value::Date(expected));
    }

    #[test]
    fn test_date_sub_days() {
        let v = eval("2026-07-04 - 10 days");
        let expected = chrono::NaiveDate::from_ymd_opt(2026, 6, 24).unwrap();
        assert_eq!(v, Value::Date(expected));
    }

    #[test]
    fn test_date_diff() {
        // diff(2026-07-04, 2026-01-01) = 184 days
        let v = eval("diff(2026-07-04, 2026-01-01)");
        assert_eq!(v, Value::Integer(184));
    }

    #[test]
    fn test_date_diff_in_weeks() {
        // diff(2026-07-04, 2026-01-01) = 184 days = 26.28... weeks
        let v = eval("diff(2026-07-04, 2026-01-01) in weeks");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "weeks");
                let f = amount.to_f64().unwrap();
                assert!(
                    (f - 184.0 / 7.0).abs() < 0.001,
                    "expected ~{} weeks, got {f}",
                    184.0 / 7.0
                );
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    #[test]
    fn test_date_add_overflow_is_error() {
        let result = Engine::new().evaluate("today + 99999999 years");
        assert!(matches!(result, Err(EvalError::TypeError(_))));
    }

    #[test]
    fn test_date_sub_overflow_is_error() {
        let result = Engine::new().evaluate("2026-01-01 - 999999999 days");
        assert!(matches!(result, Err(EvalError::TypeError(_))));
    }

    #[test]
    fn test_datetime_add_overflow_is_error() {
        let result = Engine::new().evaluate("now + 99999999 years");
        assert!(matches!(result, Err(EvalError::TypeError(_))));
    }

    #[test]
    fn test_date_add_beyond_timedelta_range_is_error() {
        // Large enough that the TimeDelta itself is out of range, not just the date.
        let result = Engine::new().evaluate("today + 99999999999999 years");
        assert!(matches!(result, Err(EvalError::TypeError(_))));
    }

    // ── M4: Modbus conversions ────────────────────────────────────────────

    #[test]
    fn test_modbus_float32_abcd() {
        // 10.5 as IEEE-754 single = 0x4128_0000 → r1=0x4128, r2=0x0000, ABCD (default)
        let v = eval("modbus::float32(0x4128, 0x0000)");
        match v {
            Value::Float(f) => assert!((f - 10.5).abs() < 1e-5, "expected 10.5, got {f}"),
            other => panic!("expected Float, got {other:?}"),
        }
    }

    #[test]
    fn test_modbus_float32_with_explicit_order() {
        let v = eval("modbus::float32(0x4128, 0x0000, ABCD)");
        assert!(matches!(v, Value::Float(f) if (f - 10.5).abs() < 1e-5));
    }

    #[test]
    fn test_modbus_float32_cdab() {
        // CDAB: r1 is low word, r2 is high word — swap the register positions
        let v = eval("modbus::float32(0x0000, 0x4128, CDAB)");
        assert!(matches!(v, Value::Float(f) if (f - 10.5).abs() < 1e-5));
    }

    #[test]
    fn test_modbus_float32le_is_cdab_alias() {
        // float32le(r1, r2) is the same as float32(r1, r2, CDAB)
        let le = eval("modbus::float32le(0x0000, 0x4128)");
        let cdab = eval("modbus::float32(0x0000, 0x4128, CDAB)");
        assert_eq!(le, cdab);
    }

    #[test]
    fn test_modbus_int32_positive() {
        // r1=0x0000, r2=0x0001 → 1
        assert_eq!(eval("modbus::int32(0x0000, 0x0001)"), Value::Integer(1));
    }

    #[test]
    fn test_modbus_int32_negative() {
        // r1=0xFFFF, r2=0xFFFF → 0xFFFF_FFFF as i32 = -1
        assert_eq!(eval("modbus::int32(0xFFFF, 0xFFFF)"), Value::Integer(-1));
    }

    #[test]
    fn test_modbus_uint32_max() {
        // 0xFFFF_FFFF as u32 = 4294967295
        assert_eq!(
            eval("modbus::uint32(0xFFFF, 0xFFFF)"),
            Value::Integer(4_294_967_295)
        );
    }

    #[test]
    fn test_modbus_uint32_cdab() {
        // CDAB: r1=0x0001 (low), r2=0x0000 (high) → 0x0000_0001 = 1
        assert_eq!(
            eval("modbus::uint32(0x0001, 0x0000, CDAB)"),
            Value::Integer(1)
        );
    }

    #[test]
    fn test_modbus_swap_word() {
        // 0x1234 → 0x3412
        assert_eq!(eval("modbus::swap::word(0x1234)"), Value::Integer(0x3412));
    }

    #[test]
    fn test_modbus_swap_byte() {
        // (0x12, 0x34) → 0x3412
        assert_eq!(
            eval("modbus::swap::byte(0x12, 0x34)"),
            Value::Integer(0x3412)
        );
    }

    #[test]
    fn test_modbus_float32_composable_with_sqrt() {
        // sqrt(modbus::float32(r1, r2)) should work (composition)
        // 100.0 as f32 = 0x42C8_0000 → r1=0x42C8, r2=0x0000
        let v = eval("sqrt(modbus::float32(0x42C8, 0x0000))");
        match v {
            Value::Float(f) => assert!((f - 10.0).abs() < 1e-4, "expected 10.0, got {f}"),
            other => panic!("expected Float, got {other:?}"),
        }
    }

    #[test]
    fn test_table_modbus() {
        let cases = [
            ("modbus::int32(0x0000, 0x0001)", "1"),
            ("modbus::uint32(0xFFFF, 0xFFFF)", "4294967295"),
            ("modbus::int32(0xFFFF, 0xFFFF)", "-1"),
            ("modbus::swap::word(0x1234)", "13330"), // 0x3412 = 13330
            ("modbus::swap::byte(0x12, 0x34)", "13330"), // 0x3412 = 13330
        ];
        for (input, expected) in cases {
            let result = Engine::new().evaluate(input).expect("evaluation failed");
            assert_eq!(result.to_string(), expected, "input: {input}");
        }
    }

    // ── Error handling ────────────────────────────────────────────────────

    #[test]
    fn test_parse_error_returns_empty_in_evaluate_line() {
        // Incomplete expression should show nothing, not an error.
        let mut e = Engine::new();
        let v = eval_line(&mut e, "2+");
        assert_eq!(
            v,
            Value::Str(String::new()),
            "incomplete expr must produce empty value"
        );
    }

    #[test]
    fn test_unknown_variable_returns_empty_in_evaluate_line() {
        let v = eval_line(&mut Engine::new(), "undefined_var");
        assert_eq!(v, Value::Str(String::new()));
    }

    #[test]
    fn test_division_by_zero_shows_error() {
        let v = eval_line(&mut Engine::new(), "1 / 0");
        assert!(
            matches!(&v, Value::Err(msg) if msg.contains("Division by zero")),
            "expected division by zero error, got {v:?}",
        );
    }

    #[test]
    fn test_empty_line_returns_empty_string() {
        assert_eq!(eval(""), Value::Str(String::new()));
    }

    #[test]
    fn test_comment_line_returns_empty_string() {
        assert_eq!(eval("# this is a comment"), Value::Str(String::new()));
    }

    #[test]
    fn test_whitespace_only_line_returns_empty_string() {
        assert_eq!(eval("   "), Value::Str(String::new()));
    }

    // ── Session / multi-line ──────────────────────────────────────────────

    #[test]
    fn test_multiple_line_references() {
        let mut e = Engine::new();
        eval_line(&mut e, "10");
        eval_line(&mut e, "20");
        let r = eval_line(&mut e, "line1 + line2");
        assert_eq!(r, Value::Integer(30));
    }

    #[test]
    fn test_variable_survives_blank_line() {
        let mut e = Engine::new();
        eval_line(&mut e, "x = 7");
        eval_line(&mut e, "");
        let r = eval_line(&mut e, "x * 2");
        assert_eq!(r, Value::Integer(14));
    }

    #[test]
    fn test_line_reference_after_comment() {
        let mut e = Engine::new();
        eval_line(&mut e, "42");
        eval_line(&mut e, "# a comment");
        // The comment still advances the line counter.
        let r = eval_line(&mut e, "line1 + 1");
        assert_eq!(r, Value::Integer(43));
    }

    #[test]
    fn test_result_sum() {
        let mut e = Engine::new();
        eval_line(&mut e, "3 + 2");
        eval_line(&mut e, "5 + 5");
        assert_eq!(eval_line(&mut e, "result: sum"), Value::Integer(15));
    }

    #[test]
    fn test_result_average() {
        let mut e = Engine::new();
        eval_line(&mut e, "10");
        eval_line(&mut e, "20");
        assert_eq!(eval_line(&mut e, "result: average"), Value::Integer(15));
    }

    #[test]
    fn test_result_median() {
        let mut e = Engine::new();
        eval_line(&mut e, "30");
        eval_line(&mut e, "10");
        eval_line(&mut e, "20");
        assert_eq!(eval_line(&mut e, "result: median"), Value::Integer(20));

        let mut e = Engine::new();
        eval_line(&mut e, "10");
        eval_line(&mut e, "20");
        eval_line(&mut e, "30");
        eval_line(&mut e, "40");
        assert_eq!(eval_line(&mut e, "result: median"), Value::Integer(25));
    }

    #[test]
    fn test_result_min_max_count() {
        let mut e = Engine::new();
        eval_line(&mut e, "30");
        eval_line(&mut e, "10");
        eval_line(&mut e, "20");
        assert_eq!(eval_line(&mut e, "result: min"), Value::Integer(10));

        let mut e = Engine::new();
        eval_line(&mut e, "30");
        eval_line(&mut e, "10");
        eval_line(&mut e, "20");
        assert_eq!(eval_line(&mut e, "result: max"), Value::Integer(30));

        let mut e = Engine::new();
        eval_line(&mut e, "30");
        eval_line(&mut e, "10");
        eval_line(&mut e, "20");
        assert_eq!(eval_line(&mut e, "result: count"), Value::Integer(3));
    }

    #[test]
    fn test_result_aggregate_only_uses_current_block_after_blank_line() {
        let mut e = Engine::new();
        eval_line(&mut e, "50000");
        eval_line(&mut e, "30000");
        assert_eq!(eval_line(&mut e, "result: sum"), Value::Integer(80000));

        eval_line(&mut e, "");
        eval_line(&mut e, "4000");
        eval_line(&mut e, "3000");
        assert_eq!(eval_line(&mut e, "result: sum"), Value::Integer(7000));
    }

    #[test]
    fn test_result_aggregate_ignores_non_numeric_lines_in_current_block() {
        let mut e = Engine::new();
        eval_line(&mut e, "10");
        eval_line(&mut e, "\"hello\"");
        eval_line(&mut e, "missing_variable");
        assert_eq!(eval_line(&mut e, "result: sum"), Value::Integer(10));
    }

    #[test]
    fn test_result_aggregate_can_be_referenced_later() {
        let mut e = Engine::new();
        eval_line(&mut e, "3 + 2");
        eval_line(&mut e, "5 + 5");
        eval_line(&mut e, "result: sum");
        assert_eq!(eval_line(&mut e, "line3 + 1"), Value::Integer(16));
    }

    #[test]
    fn test_incomplete_result_command_returns_empty_string() {
        let mut e = Engine::new();
        assert_eq!(eval_line(&mut e, "resu"), Value::Str(String::new()));
        assert_eq!(eval_line(&mut e, "result"), Value::Str(String::new()));
        assert_eq!(eval_line(&mut e, "result:"), Value::Str(String::new()));
        assert_eq!(eval_line(&mut e, "result: s"), Value::Str(String::new()));
    }

    // ── Arithmetic edge cases ─────────────────────────────────────────────

    #[test]
    fn test_chained_percent_operations() {
        // 100 + 10% = 110
        let v = eval("100 + 10%");
        assert!(
            matches!(&v, Value::Decimal(d) if *d == rust_decimal::Decimal::from(110)),
            "expected 110, got {v:?}",
        );
    }

    #[test]
    fn test_percent_subtract() {
        // 200 - 25% = 150
        let v = eval("200 - 25%");
        assert!(
            matches!(&v, Value::Decimal(d) if *d == rust_decimal::Decimal::from(150)),
            "expected 150, got {v:?}",
        );
    }

    #[test]
    fn test_negative_power() {
        // (-2) ** 3 = -8
        assert_eq!(eval("(-2) ** 3"), Value::Integer(-8));
    }

    #[test]
    fn test_negate_unit_value() {
        // Negation happens before conversion, so -1 celsius in K must give
        // 272.15, not -274.15.
        let v = eval("-1 celsius in K");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "K");
                let f = amount.to_f64().unwrap();
                assert!((f - 272.15).abs() < 0.001, "expected 272.15, got {f}");
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }

        let v = eval("-5 km in meters");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "meters");
                let f = amount.to_f64().unwrap();
                assert!((f - -5000.0).abs() < 0.001, "expected -5000, got {f}");
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    #[test]
    fn test_negate_non_numeric_is_type_error() {
        let result = Engine::new().evaluate(r#"-"abc""#);
        assert!(matches!(result, Err(EvalError::TypeError(_))));
    }

    #[test]
    fn test_modulo_negative() {
        assert_eq!(eval("-1 mod 6"), Value::Integer(5));
        assert_eq!(eval("-7 mod 3"), Value::Integer(2));
    }

    #[test]
    fn test_modulo_takes_sign_of_divisor() {
        let cases: &[(&str, &str)] = &[
            ("7 mod 3", "1"),
            ("-7 mod 3", "2"),
            ("7 mod -3", "-2"),
            ("-7 mod -3", "-1"),
            ("-1 mod 6", "5"),
            ("1 mod -6", "-5"),
            ("6 mod 6", "0"),
            ("-6 mod 6", "0"),
            ("6 mod -6", "0"),
            ("0 mod 6", "0"),
            ("0 mod -6", "0"),
            ("-13 mod 6", "5"),
            ("(0 - 1) mod 6", "5"),
            ("x = -1; x mod 6", "5"),
            ("5.5 mod 2", "1.5"),
            ("-5.5 mod 2", "0.5"),
            ("5.5 mod -2", "-0.5"),
            ("-5.5 mod -2", "-1.5"),
            ("-1 mod 2.5", "1.5"),
            ("-4.0 mod 2", "0"),
            ("sqrt(4) mod 3", "2"),
            ("-sqrt(4) mod 3", "1"),
            ("sqrt(4) mod -3", "-1"),
            ("-sqrt(4) mod -3", "-2"),
            ("-sqrt(9) mod 3", "0"),
            ("-170141183460469231731687303715884105727 mod 170141183460469231731687303715884105727", "0"),
            ("-1 mod 170141183460469231731687303715884105727", "170141183460469231731687303715884105726"),
            ("1 mod -170141183460469231731687303715884105727", "-170141183460469231731687303715884105726"),
            ("-1 mod 0", "division by zero"),
        ];
        for (input, expected) in cases {
            let mut engine = Engine::new();
            let mut got = String::new();
            for line in input.split("; ") {
                got = match engine.evaluate(line) {
                    Ok(v) => v.to_string(),
                    Err(EvalError::DivisionByZero) => "division by zero".to_owned(),
                    Err(e) => format!("error: {e}"),
                };
            }
            assert_eq!(&got, expected, "input: {input}");
        }
    }

    #[test]
    fn test_bitwise_xor() {
        assert_eq!(eval("0xFF ^ 0x0F"), Value::Integer(0xF0));
    }

    #[test]
    fn test_bit_cast_uint32_large() {
        // 0xFFFF_FFFF as uint32 = 4294967295
        assert_eq!(eval("0xFFFFFFFF as uint32"), Value::Integer(4_294_967_295));
    }

    #[test]
    fn test_bit_cast_int32_negative() {
        // 0xFFFF_FFFF as int32 = -1
        assert_eq!(eval("0xFFFFFFFF as int32"), Value::Integer(-1));
    }

    // ── Scientific functions ──────────────────────────────────────────────

    #[test]
    fn test_sin_zero() {
        let v = eval("sin(0)");
        assert!(matches!(v, Value::Float(f) if f.abs() < 1e-12));
    }

    #[test]
    fn test_cos_zero() {
        let v = eval("cos(0)");
        assert!(matches!(v, Value::Float(f) if (f - 1.0).abs() < 1e-12));
    }

    #[test]
    fn test_floor() {
        assert_eq!(eval("floor(3.9)"), Value::Float(3.0));
    }

    #[test]
    fn test_ceil() {
        assert_eq!(eval("ceil(3.1)"), Value::Float(4.0));
    }

    #[test]
    fn test_round_half_up() {
        assert_eq!(eval("round(2.5)"), Value::Float(3.0));
    }

    #[test]
    fn test_abs_positive() {
        let v = eval("abs(7)");
        assert_eq!(v, Value::Integer(7));
    }

    #[test]
    fn test_exp_zero() {
        let v = eval("exp(0)");
        assert!(matches!(v, Value::Float(f) if (f - 1.0).abs() < 1e-12));
    }

    #[test]
    fn test_ln_e() {
        let v = eval("ln(e)");
        assert!(matches!(v, Value::Float(f) if (f - 1.0).abs() < 1e-10));
    }

    // ── Developer bit functions ───────────────────────────────────────────

    #[test]
    fn test_popcount_zero() {
        assert_eq!(eval("popcount(0)"), Value::Integer(0));
    }

    #[test]
    fn test_clz_one() {
        // clz(1) for a 64-bit value = 63
        assert_eq!(eval("clz(1)"), Value::Integer(63));
    }

    #[test]
    fn test_ctz_eight() {
        // ctz(8) = ctz(0b1000) = 3
        assert_eq!(eval("ctz(8)"), Value::Integer(3));
    }

    // ── Units: additional conversions ─────────────────────────────────────

    #[test]
    fn test_unit_metres_to_feet() {
        let v = eval("1 meters in feet");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "feet");
                let f = amount.to_f64().unwrap();
                assert!((f - 3.28084).abs() < 0.001, "expected ~3.28084 ft, got {f}");
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    #[test]
    fn test_unit_celsius_to_kelvin() {
        let v = eval("0 celsius in kelvin");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "kelvin");
                let f = amount.to_f64().unwrap();
                assert!((f - 273.15).abs() < 0.01, "expected 273.15 K, got {f}");
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    #[test]
    fn test_unit_grams_to_kg() {
        let v = eval("1000 grams in kg");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "kg");
                let f = amount.to_f64().unwrap();
                assert!((f - 1.0).abs() < 0.001, "expected 1 kg, got {f}");
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    #[test]
    fn test_unit_hours_to_minutes() {
        let v = eval("2 hours in min");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "min");
                let f = amount.to_f64().unwrap();
                assert!((f - 120.0).abs() < 0.001, "expected 120 min, got {f}");
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    #[test]
    fn test_short_unit_aliases_are_known_without_lexer_duplication() {
        let v = eval("1 m in feet");
        match v {
            Value::Unit { amount, unit } => {
                assert_eq!(unit, "feet");
                let f = amount.to_f64().unwrap();
                assert!((f - 3.28084).abs() < 0.001, "expected ~3.28084 ft, got {f}");
            }
            other => panic!("expected Value::Unit, got {other:?}"),
        }
    }

    #[test]
    fn test_inline_comment_is_ignored() {
        assert_eq!(eval("2 + 2 # note"), Value::Integer(4));
    }

    #[test]
    fn test_hash_inside_string_is_not_comment() {
        assert_eq!(eval(r#""a#b""#), Value::Str("a#b".to_owned()));
    }

    #[test]
    fn test_invalid_character_is_parse_error() {
        let result = Engine::new().evaluate("@");
        assert!(matches!(result, Err(EvalError::ParseError { .. })));
    }

    #[test]
    fn test_float_promotion_does_not_coerce_non_numeric_to_zero() {
        let result = Engine::new().evaluate(r#""abc" + 1.5"#);
        assert!(matches!(result, Err(EvalError::TypeError(_))));
    }

    #[test]
    fn test_shift_count_out_of_range_is_error() {
        let result = Engine::new().evaluate("1 << 200");
        assert!(matches!(result, Err(EvalError::TypeError(_))));
    }

    #[test]
    fn test_large_integer_exponent_is_error() {
        let result = Engine::new().evaluate("2 ** 4294967296");
        assert!(matches!(result, Err(EvalError::TypeError(_))));
    }

    #[test]
    fn test_float_modulo_by_zero_is_error() {
        let result = Engine::new().evaluate("1.5 mod 0.0");
        assert!(matches!(result, Err(EvalError::DivisionByZero)));
    }

    // ── Table-driven coverage across all milestones ───────────────────────

    #[test]
    fn test_table_arithmetic() {
        let cases = [
            ("2 + 3", "5"),
            ("10 - 4", "6"),
            ("6 * 7", "42"),
            ("10 / 2", "5"),
            ("2 ** 10", "1024"),
            ("10 mod 3", "1"),
            ("-5", "-5"),
            ("2 + 3 * 4", "14"),
            ("(2 + 3) * 4", "20"),
        ];
        for (input, expected) in cases {
            let result = Engine::new().evaluate(input).expect("evaluation failed");
            assert_eq!(result.to_string(), expected, "input: {input}");
        }
    }

    #[test]
    fn test_table_number_systems() {
        let cases = [
            ("0xFF", "255"),
            ("0b1010", "10"),
            ("0o17", "15"),
            ("255 in hex", "0xFF"),
            ("255 in binary", "0b11111111"),
            ("255 in octal", "0o377"),
            ("0b1010 in hex", "0xA"),
            ("0xFF as uint8", "255"),
            ("0xFF as int8", "-1"),
            ("0xFFFF as int16", "-1"),
            ("0xFFFF as uint16", "65535"),
            ("popcount(0xFF)", "8"),
        ];
        for (input, expected) in cases {
            let result = Engine::new().evaluate(input).expect("evaluation failed");
            assert_eq!(result.to_string(), expected, "input: {input}");
        }
    }

    #[test]
    fn test_table_units() {
        // We test the display string; exact amounts already covered by dedicated tests.
        let cases = [
            ("1 km in meters", "1000 meters"),
            ("100 cm in meters", "1 meters"),
            ("1000 grams in kg", "1 kg"),
        ];
        for (input, expected) in cases {
            let result = Engine::new().evaluate(input).expect("evaluation failed");
            assert_eq!(result.to_string(), expected, "input: {input}");
        }
    }

    #[test]
    fn test_table_grammar_doc() {
        let cases = [
            ("x = 2; x * 3", "6"),
            ("x = 255 in hex", "0xFF"),
            ("300 as uint8 in hex", "0x2C"),
            ("5% of 200", "10.00"),
            ("10 - 4 - 3", "3"),
            ("1 | 2 * 3", "9"),
            ("2 ** 3 ** 2", "512"),
            ("-~0", "1"),
            ("2 * 3 km", "6 km"),
            ("(2 + 3) * 4", "20"),
            ("2 + 3 * 4 in hex", "0xE"),
            ("1 mile in km", "1.609344 km"),
            ("3 km in m", "3000 m"),
            ("255 as int8", "-1"),
            ("1 | (2 * 3)", "7"),
            ("1 << 4 + 1", "17"),
            ("-2 ** 2", "4"),
            ("-(2 ** 2)", "-4"),
            ("-1 celsius in K", "272.15 K"),
            ("2 + 3 km", "type error"),
            ("(2 + 3) km", "5 km"),
            ("2 ** 3 km", "type error"),
            ("10%", "0.10"),
            ("2 * 3 %", "0.06"),
            ("100 * 10%", "10.00"),
            ("100 + 10%", "110.00"),
            ("100 - 10%", "90.00"),
            ("5 of 200", "parse error"),
            ("-5% of 200", "parse error"),
            ("50 + 10% of 200", "parse error"),
            ("50 + (10% of 200)", "70.00"),
            ("10% of 50 + 5", "5.50"),
            ("a = b = 1", "parse error"),
            ("42", "42"),
            ("1_000_000", "1000000"),
            ("99999999999999999999999999999999999999999", "parse error"),
            ("0xFF", "255"),
            ("0b1010", "10"),
            ("0o17", "15"),
            ("0xFF_FF", "65535"),
            ("0X1f", "31"),
            ("1.5", "1.5"),
            ("1_000.5", "1000.5"),
            ("1.5e3", "1500"),
            ("2e3", "2000"),
            ("1.5E-2", "0.015"),
            (".5", "parse error"),
            ("1.", "parse error"),
            ("1,5", "parse error"),
            (r#""abc""#, "abc"),
            (r#""a\"b""#, r#"a\"b"#),
            (r#""a" + "b""#, "ab"),
            ("2026-07-04", "2026-07-04"),
            ("2026-7-4", "2026-07-04"),
            ("2026-02-30", "parse error"),
            ("2026 - 07 - 04", "2015"),
            ("7 mod 4", "3"),
            ("7 mod 3", "1"),
            ("7 % 3", "parse error"),
            ("1000-2-3", "1000-02-03"),
            ("2026-1-1 + 1", "type error"),
            (r#""a#b""#, "a#b"),
            ("1 + 2 # note", "3"),
            ("pi", "3.141592654"),
            ("e", "2.718281828"),
            ("phi", "1.618033989"),
            ("CDAB", "CDAB"),
            ("e = 5; e", "2.718281828"),
            ("foo", "unknown variable"),
            ("2 foo", "parse error"),
            ("2 in", "parse error"),
            ("2 inch", "2 inch"),
            ("sqrt 16", "parse error"),
            ("sqrt(16; 25)", "5"),
            ("modbus::float32(0x4128, 0x0000)", "10.5"),
            ("modbus_float32(0x4128, 0x0000)", "10.5"),
            ("modbus::int32(0,1)", "1"),
            ("1 / 0", "division by zero"),
            (
                "170141183460469231731687303715884105727 + 1",
                "-170141183460469231731687303715884105728",
            ),
            ("7 / 2", "3.5"),
        ];
        for (input, expected) in cases {
            let got = match Engine::new().evaluate(input) {
                Ok(v) => v.to_string(),
                Err(EvalError::ParseError { .. }) => "parse error".to_owned(),
                Err(EvalError::TypeError(_)) => "type error".to_owned(),
                Err(EvalError::UnknownVariable(_)) => "unknown variable".to_owned(),
                Err(EvalError::DivisionByZero) => "division by zero".to_owned(),
                Err(e) => panic!("input: {input}: unexpected error {e}"),
            };
            assert_eq!(got, expected, "input: {input}");
        }

        let mut comma = Engine::new().with_decimal_separator(DecimalSeparator::Comma);
        assert_eq!(comma.evaluate("1,5").unwrap().to_string(), "1.5");
    }

    #[test]
    fn test_grammar_doc_evaluation_model() {
        fn run(lines: &[&str]) -> Vec<String> {
            let mut e = Engine::new();
            lines
                .iter()
                .map(|l| e.evaluate_line(l).to_string())
                .collect()
        }

        assert_eq!(
            run(&[
                "price = 42",
                "qty = 3",
                "price * qty",
                "line3 + 1",
                "# comment",
                "line5"
            ]),
            ["42", "3", "126", "127", "", ""]
        );
        assert_eq!(run(&["x = 5", "y = x * 2", "x = 1", "y"])[3], "10");
        let errors = run(&["foo", "1 +", "1 / 0"]);
        assert_eq!(errors[..2], ["", ""]);
        assert!(errors[2].starts_with("Error: "));
        assert_eq!(
            run(&["10", "20", "", "1", "2", "3", "result: sum", "result: sum"])[6..],
            ["6", "12"]
        );
        assert_eq!(run(&["10", "20", "# note", "30", "result: sum"])[4], "30");
        assert_eq!(run(&["10", "foo", "30", "result: sum"])[3], "30");
        assert_eq!(run(&["10", "1 / 0", "30", "result: count"])[3], "2");
        assert_eq!(
            run(&[
                "10",
                "2 km",
                r#""text""#,
                "255 in hex",
                "30",
                "result: count"
            ])[5],
            "2"
        );
        assert_eq!(run(&["10", "20", "", "", "result: sum"])[4], "30");
        assert_eq!(
            run(&["1", "2", "3", "4", "result: median", "result: MEAN"])[4..],
            ["2.5", "2.5"]
        );
        assert_eq!(run(&["1", "2", "result:", "result: total"])[2..], ["", ""]);
        assert_eq!(run(&["r = 7", "r + 0"])[1], "7");
        assert_eq!(
            run(&["1", "5", "3", "result: min", "result: max", "result: avg"])[3..],
            ["1", "5", "3"]
        );
        assert!(run(&["", "result: sum"])[1].starts_with("Error: "));
    }

    #[test]
    fn test_table_overflow_does_not_panic() {
        let min = "-170141183460469231731687303715884105728";
        let wrap = "(170141183460469231731687303715884105727 + 1)";
        let cases = [
            // fuzz: integer beyond the Decimal range as a unit amount
            ("33333333333333333333333333333333333331g+1", "type error"),
            ("100000000000000000000000000000 km", "type error"),
            ("100000000000000000000000000000%", "type error"),
            ("2 km + 100000000000000000000000000000%", "type error"),
            ("79228162514264337593543950335 km * 10", "type error"),
            (
                "79228162514264337593543950335 km + 79228162514264337593543950335 km",
                "type error",
            ),
            ("10 km / 0.0000000000000000000000000001", "type error"),
            (
                "10 km / 0.0000000000000000000000000000001",
                "division by zero",
            ),
            ("5% * 79228162514264337593543950335 * 100", "type error"),
            (&format!("-{wrap}"), min),
            (&format!("{wrap} / -1"), min),
            (&format!("{wrap} mod -1"), "0"),
            (&format!("abs{wrap}"), min),
            ("5% * 100000000000000000000000000000", "type error"),
            ("100000000000000000000000000000 + 5%", "type error"),
            ("100000000000000000000000000000 - 5%", "type error"),
        ];
        for (input, expected) in cases {
            let got = match Engine::new().evaluate(input) {
                Ok(v) => v.to_string(),
                Err(EvalError::TypeError(_)) => "type error".to_owned(),
                Err(EvalError::DivisionByZero) => "division by zero".to_owned(),
                Err(e) => panic!("input: {input}: unexpected error {e}"),
            };
            assert_eq!(got, expected, "input: {input}");
        }

        for input in [
            "100000000000000000000000000000 km",
            "2 km * 100000000000000000000000000000",
            "5% * 100000000000000000000000000000",
        ] {
            assert_eq!(
                Engine::new().evaluate(input),
                Err(EvalError::TypeError(
                    "integer is out of Decimal range".into()
                )),
                "input: {input}"
            );
        }

        let mut e = Engine::new();
        for line in [
            "79228162514264337593543950335",
            "79228162514264337593543950335",
        ] {
            e.evaluate_line(line);
        }
        assert!(e.evaluate("result: sum").is_err());
        for aggregate in ["avg", "median"] {
            assert_eq!(
                e.evaluate(&format!("result: {aggregate}"))
                    .unwrap()
                    .to_string(),
                "79228162514264337593543950335"
            );
        }
    }

    #[test]
    fn test_result_aggregate_rejects_out_of_range_integer() {
        let mut e = Engine::new();
        e.evaluate_line("100000000000000000000000000000");
        e.evaluate_line("5");
        for aggregate in ["sum", "avg", "count"] {
            assert_eq!(
                e.evaluate(&format!("result: {aggregate}")),
                Err(EvalError::TypeError(
                    "integer is out of Decimal range".into()
                )),
                "aggregate: {aggregate}"
            );
        }
        assert_eq!(e.evaluate("result: su"), Err(EvalError::Incomplete));
    }

    #[test]
    fn test_nesting_limit_is_a_parse_error() {
        let deep = [
            "(".repeat(100_000) + "1",
            "f(".repeat(100_000),
            "-".repeat(100_000) + "1",
            vec!["2"; 100_000].join("**"),
            vec!["1"; 100_000].join("+"),
            "1".to_owned() + &" in hex".repeat(100_000),
        ];
        for input in deep {
            assert!(
                matches!(
                    Engine::new().evaluate(&input),
                    Err(EvalError::ParseError { .. })
                ),
                "input: {}",
                &input[..12]
            );
        }
        let nested = "(".repeat(64) + "1" + &")".repeat(64);
        assert_eq!(eval(&nested), Value::Integer(1));
        assert_eq!(eval(&vec!["1"; 200].join("+")), Value::Integer(200));
    }
}
