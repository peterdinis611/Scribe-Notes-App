//! Length units with conversion to meters as the internal base.

use crate::error::{MathError, MathResult};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LengthUnit {
    Mm,
    Cm,
    M,
    Km,
    In,
    Ft,
}

impl LengthUnit {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "mm" => Some(Self::Mm),
            "cm" => Some(Self::Cm),
            "m" => Some(Self::M),
            "km" => Some(Self::Km),
            "in" | "inch" => Some(Self::In),
            "ft" | "foot" | "feet" => Some(Self::Ft),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Mm => "mm",
            Self::Cm => "cm",
            Self::M => "m",
            Self::Km => "km",
            Self::In => "in",
            Self::Ft => "ft",
        }
    }

    /// Meters per one unit.
    pub fn to_meters(self) -> f64 {
        match self {
            Self::Mm => 0.001,
            Self::Cm => 0.01,
            Self::M => 1.0,
            Self::Km => 1000.0,
            Self::In => 0.0254,
            Self::Ft => 0.3048,
        }
    }
}

impl fmt::Display for LengthUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quantity {
    /// Magnitude in meters.
    pub meters: f64,
    /// Preferred display unit (usually the left-hand unit of an expression).
    pub display: LengthUnit,
}

impl Quantity {
    pub fn new(magnitude: f64, unit: LengthUnit) -> Self {
        Self {
            meters: magnitude * unit.to_meters(),
            display: unit,
        }
    }

    pub fn in_unit(self, unit: LengthUnit) -> f64 {
        self.meters / unit.to_meters()
    }

    pub fn add(self, other: Quantity) -> Quantity {
        Quantity {
            meters: self.meters + other.meters,
            display: self.display,
        }
    }

    pub fn sub(self, other: Quantity) -> Quantity {
        Quantity {
            meters: self.meters - other.meters,
            display: self.display,
        }
    }

    pub fn mul_scalar(self, s: f64) -> Quantity {
        Quantity {
            meters: self.meters * s,
            display: self.display,
        }
    }

    pub fn div_scalar(self, s: f64) -> MathResult<Quantity> {
        if s == 0.0 {
            return Err(MathError::new("Division by zero"));
        }
        Ok(Quantity {
            meters: self.meters / s,
            display: self.display,
        })
    }

    pub fn format_value(self) -> String {
        let mag = self.in_unit(self.display);
        format!("{} {}", trim_float(mag), self.display.name())
    }
}

fn trim_float(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        let s = format!("{:.14}", n);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

pub fn is_unit_name(name: &str) -> bool {
    LengthUnit::parse(name).is_some()
}
