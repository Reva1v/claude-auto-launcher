use super::*;

#[test]
fn a_console_without_armed_input_ends_as_lost_not_as_exhausted_keys() {
    let logger = Logger {
        root: std::path::PathBuf::new(),
        run_id: String::new(),
        enabled: false,
        timings: crate::timing::Timings::default(),
    };
    let mut t = ConsoleTerm::open(false, None, logger);
    let size = t.size();
    assert_eq!(t.wait(size), Err(UiStop::ConsoleLost));
    assert_ne!(UiStop::ConsoleLost.to_string(), UiStop::KeysExhausted.to_string());
}

#[test]
fn frame_write_homes_erases_each_line_and_below() {
    assert_eq!(frame_bytes(&["a".into(), "b".into()]), "\x1b[Ha\x1b[K\nb\x1b[K\x1b[J");
}

#[test]
fn a_full_height_frame_feeds_no_line_on_the_bottom_row() {
    // A line feed on the bottom row scrolls the buffer: the top row is lost on every paint.
    let rows: Vec<String> = (0..24).map(|i| format!("row {i}")).collect();
    assert_eq!(frame_bytes(&rows).matches('\n').count(), 23);
}

#[test]
fn preview_keys_and_size() {
    let k = parse_preview_keys("DownArrow,RightArrow,r,Enter").unwrap();
    assert_eq!(k.len(), 4);
    assert!(parse_preview_keys("Bogus").is_err());
    assert_eq!(parse_preview_size(Some("120x30")), (120, 30));
    assert_eq!(parse_preview_size(None), (78, 24));
}
