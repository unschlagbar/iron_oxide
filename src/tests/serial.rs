use std::{collections::BTreeMap, io::Cursor};

use crate::serial::{PrefixedRead, PrefixedWrite, ReadFrom, WriteTo};

#[test]
fn strings_and_vectors_round_trip() {
    let mut bytes = Vec::new();
    "grün".to_string().write_prefixed::<u32>(&mut bytes).unwrap();
    vec![1.5f64, -2.0].write_prefixed::<u32>(&mut bytes).unwrap();
    let mut data = Cursor::new(bytes.as_slice());
    assert_eq!(String::read_prefixed::<u32>(&mut data).unwrap(), "grün");
    assert_eq!(Vec::<f64>::read_prefixed::<u32>(&mut data).unwrap(), [1.5, -2.0]);
}

#[test]
fn a_string_that_is_not_utf8_is_an_error() {
    let bytes = [2, 0, 0, 0, 0xff, 0xfe];
    assert!(String::read_prefixed::<u32>(&mut Cursor::new(&bytes[..])).is_err());
}

#[test]
fn a_length_past_the_data_is_an_error() {
    let bytes = [0xff, 0xff, 0xff, 0x7f, 1, 2];
    assert!(Vec::<u64>::read_prefixed_bound::<u32>(&mut Cursor::new(&bytes[..]), usize::MAX).is_err());
    assert!(String::read_prefixed_bound::<u32>(&mut Cursor::new(&bytes[..]), usize::MAX).is_err());
}

#[test]
fn containers_read_back_with_u32_counts() {
    // More items than the default bound of the prefixed calls.
    let long: Vec<u8> = vec![7; 40_000];
    let map = BTreeMap::from([(2u32, "b".to_string()), (1, "a".to_string())]);
    let mut bytes = Vec::new();
    (&long, &map).write(&mut bytes).unwrap();
    let mut data = Cursor::new(bytes.as_slice());
    let back = <(Vec<u8>, BTreeMap<u32, String>)>::read(&mut data).unwrap();
    assert_eq!(back, (long, map));
}
