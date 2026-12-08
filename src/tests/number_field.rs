use crate::ui::parse_number;

#[test]
fn parses_point_and_comma_decimals() {
    assert_eq!(parse_number("3.5"), Some(3.5));
    assert_eq!(parse_number(" 3,5 "), Some(3.5));
    assert_eq!(parse_number("-0,25"), Some(-0.25));
    assert_eq!(parse_number("12"), Some(12.0));
}

#[test]
fn rejects_what_is_not_one_finite_number() {
    assert_eq!(parse_number(""), None);
    assert_eq!(parse_number("abc"), None);
    assert_eq!(parse_number("1,000.5"), None);
    assert_eq!(parse_number("1,2,3"), None);
    assert_eq!(parse_number("inf"), None);
    assert_eq!(parse_number("NaN"), None);
}
