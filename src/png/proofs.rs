use super::header_size;

const BOUND: usize = 33;
const PIXELS: u64 = 268_435_456;

#[kani::proof]
#[kani::unwind(10)]
#[kani::solver(cadical)]
fn png_header_size() {
    let data: [u8; BOUND] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= BOUND);
    let result = header_size(&data[..len]);
    kani::cover!(result.is_ok(), "some input is accepted");
    kani::cover!(result.is_err(), "some input is refused");
    if let Ok((width, height)) = result {
        assert!(width > 0 && height > 0, "a zero side was accepted");
        assert!(
            u64::from(width) * u64::from(height) <= PIXELS,
            "the accepted size is over the pixel cap"
        );
    }
}
