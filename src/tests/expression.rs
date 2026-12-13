use crate::ui::{Unit, parse_number};

const LENGTH: [Unit; 4] = [
    Unit { name: "mm", factor: 1.0 },
    Unit { name: "cm", factor: 10.0 },
    Unit { name: "m", factor: 1000.0 },
    Unit { name: "in", factor: 25.4 },
];

fn length(text: &str) -> Option<f64> {
    parse_number(text, &LENGTH)
}

#[test]
fn parses_point_and_comma_decimals() {
    assert_eq!(parse_number("3.5", &[]), Some(3.5));
    assert_eq!(parse_number(" 3,5 ", &[]), Some(3.5));
    assert_eq!(parse_number("-0,25", &[]), Some(-0.25));
    assert_eq!(parse_number("12", &[]), Some(12.0));
    assert_eq!(parse_number(".5", &[]), Some(0.5));
}

#[test]
fn rejects_what_is_not_one_finite_number() {
    for text in ["", "abc", "1,000.5", "1,2,3", "inf", "NaN", ".", "1/0", "2 3", "(1", "1)", "1+", "*2"] {
        assert_eq!(parse_number(text, &[]), None, "{text}");
    }
}

#[test]
fn arithmetic_follows_precedence_and_parentheses() {
    assert_eq!(parse_number("1 + 2 * 3", &[]), Some(7.0));
    assert_eq!(parse_number("(1 + 2) * 3", &[]), Some(9.0));
    assert_eq!(parse_number("12/2 - 1", &[]), Some(5.0));
    assert_eq!(parse_number("8 / 2 / 2", &[]), Some(2.0));
    assert_eq!(parse_number("-(2 - 5)", &[]), Some(3.0));
    assert_eq!(parse_number("2 * -3", &[]), Some(-6.0));
    assert_eq!(parse_number("1,5*2", &[]), Some(3.0));
}

#[test]
fn units_scale_into_the_fields_unit() {
    assert_eq!(length("3mm"), Some(3.0));
    assert_eq!(length("2 cm"), Some(20.0));
    assert_eq!(length("1in + 0,6mm"), Some(26.0));
    assert_eq!(length("12/2 + 3mm"), Some(9.0));
    assert_eq!(length("(1 + 1)cm"), Some(20.0));
    assert_eq!(length("0.5M"), Some(500.0));
    // A number without a unit is in the field's own.
    assert_eq!(length("4"), Some(4.0));
    assert_eq!(length("3 ft"), None);
    assert_eq!(parse_number("90°", &[Unit { name: "°", factor: 1.0 }]), Some(90.0));
}

#[test]
fn deep_nesting_is_refused_without_overflowing() {
    let deep = "(".repeat(100_000) + "1" + &")".repeat(100_000);
    assert_eq!(parse_number(&deep, &[]), None);
    let signs = "-".repeat(100_000) + "1";
    assert_eq!(parse_number(&signs, &[]), None);
    assert_eq!(parse_number("((((1))))", &[]), Some(1.0));
}
