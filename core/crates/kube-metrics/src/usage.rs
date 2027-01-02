//! CPU and memory, as `kubectl top` says them.

use std::iter::Sum;
use std::ops::{Add, AddAssign};

/// What something uses or has: CPU in cores, memory in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    pub cpu: f64,
    pub memory: f64,
}

impl Add for Usage {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self { cpu: self.cpu + other.cpu, memory: self.memory + other.memory }
    }
}

impl AddAssign for Usage {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

impl Sum for Usage {
    fn sum<I: Iterator<Item = Self>>(all: I) -> Self {
        all.fold(Self::default(), Self::add)
    }
}

/// `250m`.
pub fn cpu(cores: f64) -> String {
    // A number that is too large for it is the largest there is.
    format!("{}m", (cores * 1_000.0).round() as i64)
}

/// `48Mi`, and `12Ki` for what isn't one.
pub fn memory(bytes: f64) -> String {
    const MEGA: f64 = 1_048_576.0;
    match bytes > 0.0 && bytes < MEGA {
        true => format!("{}Ki", (bytes / 1024.0).round() as i64),
        false => format!("{}Mi", (bytes / MEGA).round() as i64),
    }
}

/// How much of `total` that is, in whole percent. `None` where there is no total.
pub fn percent(used: f64, total: Option<f64>) -> Option<i64> {
    let total = total.filter(|total| *total > 0.0)?;
    Some((used / total * 100.0).round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_said_as_kubectl_says_them() {
        assert_eq!([0.0, 0.0004, 0.25, 12.0].map(cpu), ["0m", "0m", "250m", "12000m"]);
        let mega = 1_048_576.0;
        assert_eq!(
            [0.0, 12_288.0, mega - 1.0, mega, 48.4 * mega, 2_048.0 * mega].map(memory),
            ["0Mi", "12Ki", "1024Ki", "1Mi", "48Mi", "2048Mi"]
        );
        assert_eq!(percent(1.0, Some(8.0)), Some(13));
        assert_eq!((percent(1.0, None), percent(1.0, Some(0.0))), (None, None));
        // Nothing is out of a number's range.
        assert_eq!(cpu(f64::MAX), format!("{}m", i64::MAX));
        assert_eq!(memory(f64::NAN), "0Mi");
        let both: Usage = [Usage { cpu: 1.0, memory: 2.0 }; 3].into_iter().sum();
        assert_eq!(both, Usage { cpu: 3.0, memory: 6.0 });
    }
}
