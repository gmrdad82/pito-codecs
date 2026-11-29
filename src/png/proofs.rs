use super::header;

const BOUND: usize = 34;
const PIXELS: u64 = 268_435_456;

fn no_message(_: std::fmt::Arguments<'_>) -> String {
    String::new()
}

#[kani::proof]
#[kani::stub(std::fmt::format, no_message)]
#[kani::unwind(20)]
fn png_header() {
    let data: [u8; BOUND] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= BOUND);
    let result = header(&data[..len]);
    kani::cover!(result.is_ok(), "some input is accepted");
    kani::cover!(result.is_err(), "some input is refused");
    if let Ok(i) = result {
        assert!(i.width > 0 && i.height > 0, "a zero side was accepted");
        assert!(
            u64::from(i.width) * u64::from(i.height) <= PIXELS,
            "the accepted size is over the pixel cap"
        );
        assert!(matches!(i.depth, 1 | 2 | 4 | 8 | 16));
    }
}
