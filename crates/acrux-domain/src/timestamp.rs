// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Wall-clock stamps for saved games and campaign packages.

use time::OffsetDateTime;

/// The current time as fixed-width RFC 3339 UTC with microseconds.
///
/// Every stamp has the same length, so stamps sort chronologically as text.
///
/// # Examples
///
/// ```
/// use acrux_domain::timestamp::utc_now_rfc3339;
///
/// let stamp = utc_now_rfc3339();
/// assert_eq!(stamp.len(), "2026-01-02T03:04:05.000006Z".len());
/// assert!(stamp.ends_with('Z'));
/// ```
#[must_use]
pub fn utc_now_rfc3339() -> String {
    format_utc(OffsetDateTime::now_utc())
}

fn format_utc(at: OffsetDateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:06}Z",
        at.year(),
        u8::from(at.month()),
        at.day(),
        at.hour(),
        at.minute(),
        at.second(),
        at.microsecond()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_utc_pads_every_field_to_fixed_width() -> Result<(), time::error::ComponentRange>
    {
        let cases = [
            (0, "1970-01-01T00:00:00.000000Z"),
            (1_767_323_045_000_006_000, "2026-01-02T03:04:05.000006Z"),
            (1_798_761_599_999_999_999, "2026-12-31T23:59:59.999999Z"),
        ];
        for (nanos, expected) in cases {
            let at = OffsetDateTime::from_unix_timestamp_nanos(nanos)?;
            assert_eq!(format_utc(at), expected);
        }
        Ok(())
    }
}
