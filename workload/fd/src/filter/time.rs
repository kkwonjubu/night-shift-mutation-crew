use anyhow::{Context, Result, anyhow};
use jiff::{Span, Timestamp, ZonedDateTime, civil::DateTime, tz::TimeZone};

use std::time::SystemTime;

/// Filter based on time ranges.
#[derive(Debug, PartialEq, Eq)]
pub enum TimeFilter {
    Before(SystemTime),
    After(SystemTime),
}

#[cfg(not(test))]
fn now() -> ZonedDateTime {
    ZonedDateTime::now()
}

#[cfg(test)]
thread_local! {
    static TESTTIME: std::cell::RefCell<Option<ZonedDateTime>> = None.into();
}

/// This allows us to set a specific time when running tests
#[cfg(test)]
fn now() -> ZonedDateTime {
    TESTTIME.with_borrow(|reftime| reftime.as_ref().cloned().unwrap_or_else(ZonedDateTime::now))
}

fn parse_timestamp(s: &str) -> Result<Timestamp> {
    match s.parse::<Span>() {
        Ok(span) => {
            let datetime = now().checked_sub(span).context("Invalid duration.")?;
            return Ok(datetime.into());
        }
        Err(e) => {
            if e.is_range() || s.starts_with('P') {
                return Err(anyhow!("'{s}' is not a valid duration\n{e}"));
            }
        }
    };
    match s.parse::<Timestamp>() {
        Ok(timestamp) => return Ok(timestamp),
        Err(e) => {
            if e.is_range() {
                return Err(anyhow!("'{s}' is not a valid date\n{e}"));
            }
        }
    };
    match s.parse::<DateTime>() {
        Ok(datetime) => {
            // Would it be better to use "compatible" instead of later?
            // later is what we used before
            return TimeZone::system()
                .to_ambiguous_timestamp(datetime)
                .later()
                .context("Invalid local datetime.");
        }
        Err(e) => {
            if e.is_range() {
                return Err(anyhow!("'{s}' is not a valid date\n{e}"));
            }
        }
    };
    // Is it worth parsing the int ourselves?
    match Timestamp::strptime("@%s", s) {
        Ok(datetime) => Ok(datetime),
        Err(e) => {
            if e.is_range() {
                Err(anyhow!("'{s}' is out of range."))
            } else {
                Err(anyhow!(
                    "'{s}' is not a valid date or duration. See Fd --help."
                ))
            }
        }
    }
}

impl TimeFilter {
    fn from_str(s: &str) -> Result<SystemTime> {
        parse_timestamp(s).and_then(|t| {
            SystemTime::try_from(t).map_err(|_| anyhow!("'{s}' is out of range for date"))
        })
    }

    pub fn before(s: &str) -> anyhow::Result<Self> {
        Self::from_str(s).map(TimeFilter::Before)
    }

    pub fn after(s: &str) -> anyhow::Result<Self> {
        Self::from_str(s).map(TimeFilter::After)
    }

    pub fn applies_to(&self, t: &SystemTime) -> bool {
        match self {
            Self::Before(limit) => t < limit,
            Self::After(limit) => t > limit,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    struct TestTime(SystemTime);

    impl TestTime {
        fn new(time: ZonedDateTime) -> Self {
            TESTTIME.with_borrow_mut(|t| *t = Some(time.clone()));
            TestTime(time.try_into().unwrap())
        }

        fn set(&mut self, time: ZonedDateTime) {
            TESTTIME.with_borrow_mut(|t| *t = Some(time.clone()));
            self.0 = time.try_into().unwrap();
        }

        fn timestamp(&self) -> SystemTime {
            self.0
        }
    }

    impl Drop for TestTime {
        fn drop(&mut self) {
            // Stop using manually set times
            TESTTIME.with_borrow_mut(|t| *t = None);
        }
    }

    #[test]
    fn is_time_filter_applicable() {
        let local_tz = TimeZone::system();
        let mut test_time = TestTime::new(
            local_tz
                .to_ambiguous_zoned_datetime("2010-10-10 10:10:10".parse::<DateTime>().unwrap())
                .later()
                .unwrap(),
        );
        let mut ref_time = test_time.timestamp();

        assert!(TimeFilter::after("1min").unwrap().applies_to(&ref_time));
        assert!(!TimeFilter::before("1min").unwrap().applies_to(&ref_time));

        let t1m_ago = ref_time - Duration::from_secs(60);
        assert!(!TimeFilter::after("30sec").unwrap().applies_to(&t1m_ago));
        assert!(TimeFilter::after("2min").unwrap().applies_to(&t1m_ago));

        assert!(TimeFilter::before("30sec").unwrap().applies_to(&t1m_ago));
        assert!(!TimeFilter::before("2min").unwrap().applies_to(&t1m_ago));

        let t10s_before = "2010-10-10 10:10:00";
        assert!(
            !TimeFilter::before(t10s_before)
                .unwrap()
                .applies_to(&ref_time)
        );
        assert!(
            TimeFilter::before(t10s_before)
                .unwrap()
                .applies_to(&t1m_ago)
        );

        assert!(
            TimeFilter::after(t10s_before)
                .unwrap()
                .applies_to(&ref_time)
        );
        assert!(!TimeFilter::after(t10s_before).unwrap().applies_to(&t1m_ago));

        let same_day = "2010-10-10";
        assert!(!TimeFilter::before(same_day).unwrap().applies_to(&ref_time));
        assert!(!TimeFilter::before(same_day).unwrap().applies_to(&t1m_ago));

        assert!(TimeFilter::after(same_day).unwrap().applies_to(&ref_time));
        assert!(TimeFilter::after(same_day).unwrap().applies_to(&t1m_ago));

        test_time.set(
            "2010-10-10T10:10:10+00:00"
                .parse::<Timestamp>()
                .unwrap()
                .to_zoned_datetime(local_tz.clone()),
        );
        ref_time = test_time.timestamp();
        let t1m_ago = ref_time - Duration::from_secs(60);
        let t10s_before = "2010-10-10T10:10:00+00:00";
        assert!(
            !TimeFilter::before(t10s_before)
                .unwrap()
                .applies_to(&ref_time)
        );
        assert!(
            TimeFilter::before(t10s_before)
                .unwrap()
                .applies_to(&t1m_ago)
        );

        assert!(
            TimeFilter::after(t10s_before)
                .unwrap()
                .applies_to(&ref_time)
        );
        assert!(!TimeFilter::after(t10s_before).unwrap().applies_to(&t1m_ago));

        let ref_timestamp = 1707723412u64; // Mon Feb 12 07:36:52 UTC 2024
        test_time.set(
            "2024-02-12T07:36:52+00:00"
                .parse::<Timestamp>()
                .unwrap()
                .to_zoned_datetime(local_tz),
        );
        ref_time = test_time.timestamp();
        let t1m_ago = ref_time - Duration::from_secs(60);
        let t1s_later = ref_time + Duration::from_secs(1);
        // Timestamp only supported via '@' prefix
        assert!(TimeFilter::before(&ref_timestamp.to_string()).is_err());
        assert!(
            TimeFilter::before(&format!("@{ref_timestamp}"))
                .unwrap()
                .applies_to(&t1m_ago)
        );
        assert!(
            !TimeFilter::before(&format!("@{ref_timestamp}"))
                .unwrap()
                .applies_to(&t1s_later)
        );
        assert!(
            !TimeFilter::after(&format!("@{ref_timestamp}"))
                .unwrap()
                .applies_to(&t1m_ago)
        );
        assert!(
            TimeFilter::after(&format!("@{ref_timestamp}"))
                .unwrap()
                .applies_to(&t1s_later)
        );
    }

    #[test]
    fn out_of_range_unix_timestamp_is_rejected() {
        // A '@' timestamp large enough to overflow SystemTime must return
        // None rather than panicking.
        assert!(TimeFilter::before(&format!("@{}", u64::MAX)).is_err());
        assert!(TimeFilter::after(&format!("@{}", u64::MAX)).is_err());
    }

    fn parse_error_starts_with(actual: &str, expected: &str) {
        match parse_timestamp(actual) {
            Ok(_) => panic!("Did not get an error when parsing '{actual}'"),
            Err(e) => {
                let msg = e.to_string();
                assert!(
                    msg.starts_with(expected),
                    "Parsing '{actual}' created error '{msg}' which doesn't start with '{expected}'"
                );
            }
        }
    }

    #[test]
    fn use_applicable_error_messages() {
        parse_error_starts_with("P6", "'P6' is not a valid duration");
        parse_error_starts_with("9999999years", "'9999999years' is not a valid duration");
        parse_error_starts_with("2026-13-01", "'2026-13-01' is not a valid date");
        parse_error_starts_with(
            "2026-12-01T06:65:21Z",
            "'2026-12-01T06:65:21Z' is not a valid date\n",
        );
        parse_error_starts_with("@253402301799", "'@253402301799' is out of range.");
    }
}

/// Boundary tests for the strictness of the comparison in `TimeFilter::applies_to`.
///
/// `--changed-before` and `--changed-within` are both exclusive at their cutoff,
/// so a file whose modification time lands *exactly* on the cutoff matches
/// neither one. The instants on either side of the cutoff are the controls.
#[cfg(test)]
mod cutoff_boundary_73661aa5 {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    // 2024-02-12T07:36:52Z
    const CUTOFF_EPOCH_SECS: u64 = 1_707_723_412;

    #[test]
    fn exact_cutoff_matches_neither_direction_73661aa5() {
        let cutoff = UNIX_EPOCH + Duration::from_secs(CUTOFF_EPOCH_SECS);
        let spec = format!("@{CUTOFF_EPOCH_SECS}");
        let older = cutoff - Duration::from_secs(1);
        let newer = cutoff + Duration::from_secs(1);

        let before = TimeFilter::before(&spec).unwrap();
        let after = TimeFilter::after(&spec).unwrap();

        // Controls: the instants just either side of the cutoff keep their
        // documented outcome in both directions.
        assert!(
            before.applies_to(&older),
            "a file modified 1s before the --changed-before cutoff must match"
        );
        assert!(
            !before.applies_to(&newer),
            "a file modified 1s after the --changed-before cutoff must not match"
        );
        assert!(
            !after.applies_to(&older),
            "a file modified 1s before the --changed-within cutoff must not match"
        );
        assert!(
            after.applies_to(&newer),
            "a file modified 1s after the --changed-within cutoff must match"
        );

        // The boundary itself is excluded from both filters.
        assert!(
            !before.applies_to(&cutoff),
            "a file modified exactly at the --changed-before cutoff is not older than it"
        );
        assert!(
            !after.applies_to(&cutoff),
            "a file modified exactly at the --changed-within cutoff is not newer than it"
        );
    }

    struct TestTime(SystemTime);

    impl TestTime {
        fn new(epoch_secs: u64) -> Self {
            let now: ZonedDateTime = (UNIX_EPOCH + Duration::from_secs(epoch_secs))
                .try_into()
                .unwrap();
            TESTTIME.with_borrow_mut(|t| *t = Some(now.clone()));
            TestTime(now.try_into().unwrap())
        }

        fn timestamp(&self) -> SystemTime {
            self.0
        }
    }

    impl Drop for TestTime {
        fn drop(&mut self) {
            TESTTIME.with_borrow_mut(|t| *t = None);
        }
    }

    #[test]
    fn zero_duration_cutoff_is_excluded_73661aa5() {
        // With the reference time pinned, "0sec" resolves to exactly that
        // instant, so the cutoff and the file's mtime are the same SystemTime.
        let test_time = TestTime::new(CUTOFF_EPOCH_SECS);
        let now = test_time.timestamp();

        let before = TimeFilter::before("0sec").unwrap();
        let after = TimeFilter::after("0sec").unwrap();

        assert!(
            !before.applies_to(&now),
            "'--changed-before 0sec' must not match a file modified right now"
        );
        assert!(
            !after.applies_to(&now),
            "'--changed-within 0sec' must not match a file modified right now"
        );

        // Controls: a file modified a second earlier / later still matches.
        assert!(before.applies_to(&(now - Duration::from_secs(1))));
        assert!(after.applies_to(&(now + Duration::from_secs(1))));
    }
}

#[cfg(test)]
mod time_boundary_3d79608a {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    /// Mon Feb 12 07:36:52 UTC 2024, a fixed epoch so boundary equality is
    /// deterministic and never depends on the wall clock.
    const BOUND_SECS: u64 = 1_707_723_412;

    fn bound_system_time() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(BOUND_SECS)
    }

    fn one_second_inside() -> SystemTime {
        bound_system_time() + Duration::from_secs(1)
    }

    fn one_second_outside() -> SystemTime {
        bound_system_time() - Duration::from_secs(1)
    }

    #[test]
    fn after_filter_excludes_item_exactly_on_boundary_3d79608a() {
        let bound = TimeFilter::after(&format!("@{BOUND_SECS}")).unwrap();
        // The parsed bound is exactly the fixed instant we test against.
        assert_eq!(bound, TimeFilter::After(bound_system_time()));

        // Control: items strictly inside the window are returned.
        assert!(bound.applies_to(&one_second_inside()));
        // An item sitting exactly on the lower limit is filtered out.
        assert!(!bound.applies_to(&bound_system_time()));
        // Control: items strictly outside the window are filtered out.
        assert!(!bound.applies_to(&one_second_outside()));
    }

    #[test]
    fn before_filter_excludes_item_exactly_on_boundary_3d79608a() {
        let bound = TimeFilter::before(&format!("@{BOUND_SECS}")).unwrap();
        assert_eq!(bound, TimeFilter::Before(bound_system_time()));

        // Control: items strictly inside the window are returned.
        assert!(bound.applies_to(&one_second_outside()));
        // An item sitting exactly on the upper limit is filtered out.
        assert!(!bound.applies_to(&bound_system_time()));
        // Control: items strictly outside the window are filtered out.
        assert!(!bound.applies_to(&one_second_inside()));
    }
}
