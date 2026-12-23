use super::*;

#[test]
fn a_length_reads_as_a_clock() {
    let clock = |seconds| clock(Duration::from_secs(seconds));
    assert_eq!([clock(0), clock(7), clock(75)], ["0:00", "0:07", "1:15"]);
}
