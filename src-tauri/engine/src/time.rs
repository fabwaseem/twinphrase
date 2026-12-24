// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Dates as exchange files write them: `20260131T142500Z`.
pub fn write(ms: i64) -> String {
    let (d, s) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000) / 1000);
    let (y, m, day) = civil(d);
    format!("{y:04}{m:02}{day:02}T{:02}{:02}{:02}Z", s / 3600, s / 60 % 60, s % 60)
}
pub fn read(s: &str) -> Option<i64> {
    let d: Vec<i64> = s.bytes().filter(u8::is_ascii_digit).map(|b| i64::from(b - b'0')).collect();
    let n = |a: usize, b: usize| d.get(a..b).map(|x| x.iter().fold(0, |s, v| s * 10 + v));
    let (y, m, day) = (n(0, 4)?, n(4, 6)?, n(6, 8)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&day) {
        return None;
    }
    let t = n(8, 10).unwrap_or(0) * 3600 + n(10, 12).unwrap_or(0) * 60 + n(12, 14).unwrap_or(0);
    Some((days(y, m, day) * 86400 + t) * 1000)
}
pub fn day(ms: i64) -> String {
    let (y, m, d) = civil(ms.div_euclid(86_400_000));
    format!("{y:04}-{m:02}-{d:02}")
}
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}
fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1)
}
#[cfg(test)]
#[test]
fn both_ways() {
    for t in ["20260131T142500Z", "19691231T235959Z", "20240229T000000Z", "21000301T010203Z"] {
        assert_eq!(write(read(t).unwrap()), t);
    }
    assert_eq!(read("rubbish"), None);
}
