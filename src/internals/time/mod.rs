use std::num::NonZero;

use chrono::{DateTime, Datelike, TimeZone, Timelike, Utc, Local};
use rusqlite::types::{FromSqlError,ValueRef,ToSqlOutput,Value,FromSqlResult,ToSql,FromSql};

const YEAR_SHIFT:   u64 = 50;
const MONTH_SHIFT:  u64 = 46;
const DAY_SHIFT:    u64 = 41;
const HOUR_SHIFT:   u64 = 36;
const MINUTE_SHIFT: u64 = 30;
const SECOND_SHIFT: u64 = 24;

const YEAR_MASK:   u64 = 0x1FFF; // 13 bits
const MONTH_MASK:  u64 = 0x000F; //  4 bits
const DAY_MASK:    u64 = 0x001F; //  5 bits
const HOUR_MASK:   u64 = 0x001F; //  5 bits
const MINUTE_MASK: u64 = 0x003F; //  6 bits
const SECOND_MASK: u64 = 0x003F; //  6 bits
const SUBSEC_MASK: u64 = 0x00FF_FFFF; // 24 bits

const NANOS_PER_TICK: u32 = 100;

/// TimeStamp is a 'hack'.
///
/// It is a ways to represent dates between C.E.: 0 -> 8191
/// with a **63**bit integer to 100 microsecond
/// (0.1 millisecond) precision.
///
/// The 63bit instead of 64 bit is an explicit choice so if
/// compared or treated as a signed value, the comparison is
/// still valid.
///
/// Fun quick is if read in base 10, the value is human readable
/// as a C.E. day in YYYYMMMDD format.
///
/// Because of this quick is additional `NonZero` safe.
/// 
#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Debug)]
#[repr(transparent)]
pub struct TimeStamp {
    inner: NonZero<u64>,
}
impl std::fmt::Display for TimeStamp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let unpacked = packed_to_datetime(self.inner.get()).expect("Failed to unpack");
        let s = unpacked.to_rfc3339_opts(chrono::format::SecondsFormat::Micros, true); 
        f.write_str(&s)
    }
}
impl TimeStamp {
    pub fn to_chrono(&self) -> DateTime<Utc> {
        packed_to_datetime(self.inner.get()).expect("Failed to unpack")
    }
}
impl ToSql for TimeStamp {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::Owned(Value::Integer(self.inner.get() as i64)))
    }
}
impl FromSql for TimeStamp {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        match value {
            ValueRef::Integer(x) => {
                let inner = NonZero::new(x as u64)
                    .ok_or_else(|| FromSqlError::OutOfRange(x))?;
                // validate the date makes sense
                let _ = packed_to_datetime(inner.get())
                    .map_err(|e| FromSqlError::Other(e.into()))?;
                Ok(TimeStamp { inner })
            }
            _ => Err(FromSqlError::InvalidType)
        }
    }
}

pub fn now() -> TimeStamp {
    let utc = DateTime::<Utc>::from(Local::now());
    datetime_to_packed(utc).unwrap()
}

pub fn datetime_to_packed(dt: DateTime<Utc>) -> Result<TimeStamp, &'static str> {
    let year = dt.year();
    if year < 0 || year > YEAR_MASK as i32 {
        return Err("year out of 13-bit range");
    }
    let subsec_ticks = dt.nanosecond() / NANOS_PER_TICK;

    let dt: u64 = {
          (year as u64)        << YEAR_SHIFT
        | (dt.month() as u64)  << MONTH_SHIFT
        | (dt.day() as u64)    << DAY_SHIFT
        | (dt.hour() as u64)   << HOUR_SHIFT
        | (dt.minute() as u64) << MINUTE_SHIFT
        | (dt.second() as u64) << SECOND_SHIFT
        | (subsec_ticks as u64)
    };
    Ok(TimeStamp { inner: NonZero::new(dt).expect("stamp cannot be zero, Jan-01 is non-zero") })
}

pub fn packed_to_datetime(packed: u64) -> Result<DateTime<Utc>, &'static str> {
    if packed >> 63 != 0 {
        return Err("bit 63 is set; value exceeds u63");
    }
    let year   = ((packed >> YEAR_SHIFT)   & YEAR_MASK)   as i32;
    let month  = ((packed >> MONTH_SHIFT)  & MONTH_MASK)  as u32;
    let day    = ((packed >> DAY_SHIFT)    & DAY_MASK)    as u32;
    let hour   = ((packed >> HOUR_SHIFT)   & HOUR_MASK)   as u32;
    let minute = ((packed >> MINUTE_SHIFT) & MINUTE_MASK) as u32;
    let second = ((packed >> SECOND_SHIFT) & SECOND_MASK) as u32;
    let nanos  = (packed & SUBSEC_MASK) as u32 * NANOS_PER_TICK;

    Utc.with_ymd_and_hms(year, month, day, hour, minute, second)
        .single()
        .map(|dt| dt + chrono::Duration::nanoseconds(nanos as i64))
        .ok_or("invalid date/time field values")
}

fn unix_time(secs: i64, nsecs: i64) -> Result<TimeStamp,&'static str> {
	let ts = secs * 1_000_000_000i64 + nsecs;
	datetime_to_packed(DateTime::<Utc>::from_timestamp_nanos(ts))
}

/// Returns the packed time type
pub trait PackedTime {
    fn is_symlink(&self) -> bool;
    fn is_file(&self) -> bool;
    fn is_dir(&self) -> bool;
    fn is_special(&self) -> bool {
        !(self.is_symlink() || self.is_file() || self.is_dir())
    }

	fn packed_atime(&self) -> Result<TimeStamp,&'static str>;
	fn packed_mtime(&self) -> Result<TimeStamp,&'static str>;
	fn packed_ctime(&self) -> Result<TimeStamp,&'static str>;
}
impl<T:std::os::unix::fs::MetadataExt> PackedTime for T {
    
    fn is_symlink(&self) -> bool {
        0 != self.mode() & libc::S_IFLNK
    }
    fn is_file(&self) -> bool {
        0 != self.mode() & libc::S_IFREG
    }
    fn is_dir(&self) -> bool {
        0 != self.mode() & libc::S_IFDIR
    }

	fn packed_atime(&self) -> Result<TimeStamp,&'static str> {
		unix_time(self.atime(), self.atime_nsec())
	}	
	fn packed_mtime(&self) -> Result<TimeStamp,&'static str> {
		unix_time(self.mtime(), self.mtime_nsec())
	}
	fn packed_ctime(&self) -> Result<TimeStamp,&'static str> {
		unix_time(self.ctime(), self.ctime_nsec())
	}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_roundtrip_basic() {
        let dt = Utc.with_ymd_and_hms(2024, 3, 15, 14, 30, 45).unwrap();
        let packed: TimeStamp = datetime_to_packed(dt).expect("Failed to pack");
        let unpacked = packed.to_chrono();

        assert_eq!(dt.year(), unpacked.year());
        assert_eq!(dt.month(), unpacked.month());
        assert_eq!(dt.day(), unpacked.day());
        assert_eq!(dt.hour(), unpacked.hour());
        assert_eq!(dt.minute(), unpacked.minute());
        assert_eq!(dt.second(), unpacked.second());
    }

    #[test]
    fn test_roundtrip_with_nanoseconds() {
        let dt = Utc.with_ymd_and_hms(2024, 3, 15, 14, 30, 45).unwrap()
            + chrono::Duration::nanoseconds(123456789);

        let packed: TimeStamp = datetime_to_packed(dt).expect("Failed to pack");
        let unpacked = packed.to_chrono();

        let expected_nanos = (dt.nanosecond() / NANOS_PER_TICK) * NANOS_PER_TICK;
        assert_eq!(expected_nanos, unpacked.nanosecond());
    }

    #[test]
    fn test_precision_loss() {
        let dt = Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).unwrap()
            + chrono::Duration::nanoseconds(150);

        let packed = datetime_to_packed(dt).expect("Failed to pack");
        let unpacked = packed.to_chrono();

        assert_eq!(100, unpacked.nanosecond());
    }

    #[test]
    fn test_year_boundaries() {
        let dt_year_0 = Utc.with_ymd_and_hms(0, 1, 1, 0, 0, 0).unwrap();
        let packed = datetime_to_packed(dt_year_0).expect("Failed to pack year 0");
        let unpacked = packed.to_chrono();
        assert_eq!(0, unpacked.year());

        let max_year = YEAR_MASK as i32;
        let dt_max = Utc.with_ymd_and_hms(max_year, 12, 31, 23, 59, 59).unwrap();
        let packed = datetime_to_packed(dt_max).expect("Failed to pack max year");
        let unpacked = packed.to_chrono();
        assert_eq!(max_year, unpacked.year());
    }

    #[test]
    fn test_year_out_of_range() {
        let year_too_large = (YEAR_MASK as i32) + 1;
        let dt = Utc.with_ymd_and_hms(year_too_large, 1, 1, 0, 0, 0).unwrap();
        let result = datetime_to_packed(dt);
        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), "year out of 13-bit range");
    }

    #[test]
    fn test_bit_63_check() {
        let invalid_packed = 1u64 << 63;
        let result = packed_to_datetime(invalid_packed);
        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), "bit 63 is set; value exceeds u63");
    }

    #[test]
    fn test_max_subsecond_ticks() {
        let dt = Utc.with_ymd_and_hms(2024, 6, 15, 12, 0, 0).unwrap()
            + chrono::Duration::nanoseconds(999_999_900);

        let packed = datetime_to_packed(dt).expect("Failed to pack");
        let unpacked = packed.to_chrono();

        assert_eq!(999_999_900, unpacked.nanosecond());
    }

    #[test]
    fn test_all_fields_max() {
        let dt = Utc.with_ymd_and_hms(8191, 12, 31, 23, 59, 59).unwrap()
            + chrono::Duration::nanoseconds(999_999_900);

        let packed = datetime_to_packed(dt).expect("Failed to pack");
        let unpacked = packed.to_chrono();

        assert_eq!(8191, unpacked.year());
        assert_eq!(12, unpacked.month());
        assert_eq!(31, unpacked.day());
        assert_eq!(23, unpacked.hour());
        assert_eq!(59, unpacked.minute());
        assert_eq!(59, unpacked.second());
    }
}

