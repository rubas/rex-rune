use super::*;

#[test]
fn a_length_reads_as_a_clock() {
    let clock = |seconds| clock(Duration::from_secs(seconds));
    assert_eq!([clock(0), clock(7), clock(75)], ["0:00", "0:07", "1:15"]);
}

#[cfg(unix)]
#[test]
fn the_command_reads_the_sound_and_prints_the_words() {
    let command = |line: &str| ["sh", "-c", line].map(str::to_owned);
    let said = words(&command("printf ' %s \\n' \"$(cat)\""), b"too tight");
    assert_eq!(said.as_deref(), Some("too tight"));
    assert_eq!(words(&command("cat; exit 1"), b"too tight"), None);
    assert_eq!(words(&[], b"too tight"), None);
}
