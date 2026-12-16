//! Physical units of the calc engine (`calc/units.h`).
//!
//! A quantity is a number in SI base units plus the (compound) display unit it was written in,
//! so arithmetic never loses precision and "1 km + 500 m" shows "1,5 km". Units are products of
//! known units with integer powers (km·h⁻¹). Temperatures are linear (delta) units in arithmetic;
//! their offsets (°C, °F) are applied only by explicit conversions ("20°C to °F").

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::CalcLocale;

/// The number of base dimensions: length, mass, time, temperature, data (bits), angle.
pub const DIMENSION_COUNT: usize = 6;
/// The exponents of the base dimensions.
pub type Dimension = [i32; DIMENSION_COUNT];

const NONE: Dimension = [0, 0, 0, 0, 0, 0];
const LENGTH: Dimension = [1, 0, 0, 0, 0, 0];
const MASS: Dimension = [0, 1, 0, 0, 0, 0];
const TIME: Dimension = [0, 0, 1, 0, 0, 0];
const TEMPERATURE: Dimension = [0, 0, 0, 1, 0, 0];
const DATA: Dimension = [0, 0, 0, 0, 1, 0];
const ANGLE: Dimension = [0, 0, 0, 0, 0, 1];
const AREA: Dimension = [2, 0, 0, 0, 0, 0];
const VOLUME: Dimension = [3, 0, 0, 0, 0, 0];
const SPEED: Dimension = [1, 0, -1, 0, 0, 0];
const FORCE: Dimension = [1, 1, -2, 0, 0, 0];
const ENERGY: Dimension = [2, 1, -2, 0, 0, 0];
const POWER: Dimension = [2, 1, -3, 0, 0, 0];
const PRESSURE: Dimension = [-1, 1, -2, 0, 0, 0];
const FREQUENCY: Dimension = [0, 0, -1, 0, 0, 0];

/// A known unit.
#[derive(Debug, PartialEq)]
pub struct UnitDef {
    /// The display symbol (English and default).
    pub symbol: &'static str,
    /// The Polish display symbol, "" when the same.
    pub symbol_pl: &'static str,
    /// The German display symbol, "" when the same.
    pub symbol_de: &'static str,
    pub dimension: Dimension,
    /// The value of one unit in SI base units (bits for data, radians for angles).
    pub factor: f64,
    /// The affine offset in kelvin (°C, °F); used only by conversions.
    pub offset: f64,
    /// For km², cm³, …: the index of the unit this is a power of …
    pub power_of: Option<usize>,
    /// … and that power.
    pub power: i32,
}

impl UnitDef {
    pub fn display_symbol(&self, locale: CalcLocale) -> &'static str {
        match locale {
            CalcLocale::Polish if !self.symbol_pl.is_empty() => self.symbol_pl,
            CalcLocale::German if !self.symbol_de.is_empty() => self.symbol_de,
            _ => self.symbol,
        }
    }

    pub fn is_temperature(&self) -> bool {
        self.dimension == TEMPERATURE
    }

    /// The index of this unit in the table.
    pub fn index(&'static self) -> usize {
        UNITS
            .iter()
            .position(|u| std::ptr::eq(u, self))
            .unwrap_or(0)
    }
}

const fn unit(symbol: &'static str, dimension: Dimension, factor: f64) -> UnitDef {
    UnitDef {
        symbol,
        symbol_pl: "",
        symbol_de: "",
        dimension,
        factor,
        offset: 0.0,
        power_of: None,
        power: 1,
    }
}

const fn unit_l(
    symbol: &'static str,
    dimension: Dimension,
    factor: f64,
    pl: &'static str,
    de: &'static str,
) -> UnitDef {
    UnitDef {
        symbol,
        symbol_pl: pl,
        symbol_de: de,
        dimension,
        factor,
        offset: 0.0,
        power_of: None,
        power: 1,
    }
}

const fn power_unit(
    symbol: &'static str,
    dimension: Dimension,
    factor: f64,
    of: usize,
    power: i32,
) -> UnitDef {
    UnitDef {
        symbol,
        symbol_pl: "",
        symbol_de: "",
        dimension,
        factor,
        offset: 0.0,
        power_of: Some(of),
        power,
    }
}

const fn temperature_unit(symbol: &'static str, factor: f64, offset: f64) -> UnitDef {
    UnitDef {
        symbol,
        symbol_pl: "",
        symbol_de: "",
        dimension: TEMPERATURE,
        factor,
        offset,
        power_of: None,
        power: 1,
    }
}

// Indices into UNITS used by other entries and by the simplifier.
const MM: usize = 0;
const CM: usize = 1;
const DM: usize = 2;
const M: usize = 3;
const KM: usize = 4;
const UM: usize = 5;
const INCH: usize = 6;
const FT: usize = 7;
const YD: usize = 8;
const MI: usize = 9;
const NMI: usize = 10;
const MG: usize = 11;
const G: usize = 12;
const DAG: usize = 13;
const KG: usize = 14;
const TONNE: usize = 15;
const OZ: usize = 16;
const LB: usize = 17;
const MS: usize = 18;
const S: usize = 19;
const MIN: usize = 20;
const H: usize = 21;
const DAY: usize = 22;
const WEEK: usize = 23;
const MONTH: usize = 24;
const YEAR: usize = 25;
const MM2: usize = 26;
const CM2: usize = 27;
const DM2: usize = 28;
const M2: usize = 29;
const KM2: usize = 30;
const HA: usize = 31;
const ARE: usize = 32;
const MM3: usize = 33;
const CM3: usize = 34;
const DM3: usize = 35;
const M3: usize = 36;
const ML: usize = 37;
const CL: usize = 38;
const DL: usize = 39;
const L: usize = 40;
const GAL: usize = 41;
const MPH: usize = 42;
const BIT: usize = 43;
const BYTE: usize = 44;
const KB: usize = 45;
const MB: usize = 46;
const GB: usize = 47;
const TB: usize = 48;
const KIB: usize = 49;
const MIB: usize = 50;
const GIB: usize = 51;
const TIB: usize = 52;
const KBIT: usize = 53;
const MBIT: usize = 54;
const GBIT: usize = 55;
const J: usize = 56;
const KJ: usize = 57;
const MJ: usize = 58;
const WH: usize = 59;
const KWH: usize = 60;
const MWH: usize = 61;
const KCAL: usize = 62;
const W: usize = 63;
const KW: usize = 64;
const MW: usize = 65;
const KM_POWER: usize = 66;
const HP: usize = 67;
const N: usize = 68;
const KN: usize = 69;
const PA: usize = 70;
const HPA: usize = 71;
const KPA: usize = 72;
const MPA: usize = 73;
const BAR: usize = 74;
const HZ: usize = 75;
const KHZ: usize = 76;
const MHZ: usize = 77;
const GHZ: usize = 78;
const KELVIN: usize = 79;
const CELSIUS: usize = 80;
const FAHRENHEIT: usize = 81;
const RAD: usize = 82;
const DEG: usize = 83;

const DAY_S: f64 = 86400.0;
const YEAR_S: f64 = 365.25 * DAY_S;

/// Every known unit.
pub static UNITS: [UnitDef; 84] = [
    unit("mm", LENGTH, 1e-3),
    unit("cm", LENGTH, 1e-2),
    unit("dm", LENGTH, 1e-1),
    unit("m", LENGTH, 1.0),
    unit("km", LENGTH, 1e3),
    unit("µm", LENGTH, 1e-6),
    unit("in", LENGTH, 0.0254),
    unit("ft", LENGTH, 0.3048),
    unit("yd", LENGTH, 0.9144),
    unit("mi", LENGTH, 1609.344),
    unit("nmi", LENGTH, 1852.0),
    unit("mg", MASS, 1e-6),
    unit("g", MASS, 1e-3),
    unit("dag", MASS, 1e-2),
    unit("kg", MASS, 1.0),
    unit("t", MASS, 1e3),
    unit("oz", MASS, 0.028349523125),
    unit("lb", MASS, 0.45359237),
    unit("ms", TIME, 1e-3),
    unit("s", TIME, 1.0),
    unit("min", TIME, 60.0),
    unit("h", TIME, 3600.0),
    unit("d", TIME, DAY_S),
    unit_l("wk", TIME, 7.0 * DAY_S, "tydz.", "Wo."),
    unit_l("mo", TIME, YEAR_S / 12.0, "mies.", "Mon."),
    unit_l("yr", TIME, YEAR_S, "r.", "J."),
    power_unit("mm²", AREA, 1e-6, MM, 2),
    power_unit("cm²", AREA, 1e-4, CM, 2),
    power_unit("dm²", AREA, 1e-2, DM, 2),
    power_unit("m²", AREA, 1.0, M, 2),
    power_unit("km²", AREA, 1e6, KM, 2),
    unit("ha", AREA, 1e4),
    unit("a", AREA, 1e2),
    power_unit("mm³", VOLUME, 1e-9, MM, 3),
    power_unit("cm³", VOLUME, 1e-6, CM, 3),
    power_unit("dm³", VOLUME, 1e-3, DM, 3),
    power_unit("m³", VOLUME, 1.0, M, 3),
    unit("ml", VOLUME, 1e-6),
    unit("cl", VOLUME, 1e-5),
    unit("dl", VOLUME, 1e-4),
    unit("l", VOLUME, 1e-3),
    unit("gal", VOLUME, 0.003785411784),
    unit("mph", SPEED, 0.44704),
    unit("b", DATA, 1.0),
    unit("B", DATA, 8.0),
    unit("kB", DATA, 8e3),
    unit("MB", DATA, 8e6),
    unit("GB", DATA, 8e9),
    unit("TB", DATA, 8e12),
    unit("KiB", DATA, 8.0 * 1024.0),
    unit("MiB", DATA, 8.0 * 1024.0 * 1024.0),
    unit("GiB", DATA, 8.0 * 1024.0 * 1024.0 * 1024.0),
    unit("TiB", DATA, 8.0 * 1024.0 * 1024.0 * 1024.0 * 1024.0),
    unit("kb", DATA, 1e3),
    unit("Mb", DATA, 1e6),
    unit("Gb", DATA, 1e9),
    unit("J", ENERGY, 1.0),
    unit("kJ", ENERGY, 1e3),
    unit("MJ", ENERGY, 1e6),
    unit("Wh", ENERGY, 3600.0),
    unit("kWh", ENERGY, 3.6e6),
    unit("MWh", ENERGY, 3.6e9),
    unit("kcal", ENERGY, 4184.0),
    unit("W", POWER, 1.0),
    unit("kW", POWER, 1e3),
    unit("MW", POWER, 1e6),
    unit("KM", POWER, 735.49875),
    unit("hp", POWER, 745.699_871_582_270_2),
    unit("N", FORCE, 1.0),
    unit("kN", FORCE, 1e3),
    unit("Pa", PRESSURE, 1.0),
    unit("hPa", PRESSURE, 1e2),
    unit("kPa", PRESSURE, 1e3),
    unit("MPa", PRESSURE, 1e6),
    unit("bar", PRESSURE, 1e5),
    unit("Hz", FREQUENCY, 1.0),
    unit("kHz", FREQUENCY, 1e3),
    unit("MHz", FREQUENCY, 1e6),
    unit("GHz", FREQUENCY, 1e9),
    temperature_unit("K", 1.0, 0.0),
    temperature_unit("°C", 1.0, 273.15),
    temperature_unit("°F", 5.0 / 9.0, 459.67 * 5.0 / 9.0),
    unit("rad", ANGLE, 1.0),
    unit("°", ANGLE, std::f64::consts::PI / 180.0),
];

const ALIASES: &[(&str, usize)] = &[
    ("mm", MM),
    ("cm", CM),
    ("dm", DM),
    ("m", M),
    ("km", KM),
    ("µm", UM),
    ("μm", UM),
    ("um", UM),
    ("in", INCH),
    ("inch", INCH),
    ("inches", INCH),
    ("cal", INCH),
    ("cali", INCH),
    ("cale", INCH),
    ("ft", FT),
    ("foot", FT),
    ("feet", FT),
    ("yd", YD),
    ("yard", YD),
    ("yards", YD),
    ("mi", MI),
    ("mile", MI),
    ("miles", MI),
    ("mila", MI),
    ("mil", MI),
    ("nmi", NMI),
    ("mg", MG),
    ("g", G),
    ("dag", DAG),
    ("dkg", DAG),
    ("kg", KG),
    ("t", TONNE),
    ("oz", OZ),
    ("lb", LB),
    ("lbs", LB),
    ("ms", MS),
    ("s", S),
    ("sec", S),
    ("sek", S),
    ("second", S),
    ("seconds", S),
    ("sekunda", S),
    ("sekundy", S),
    ("sekund", S),
    ("sekundę", S),
    ("min", MIN),
    ("minute", MIN),
    ("minutes", MIN),
    ("minuta", MIN),
    ("minuty", MIN),
    ("minut", MIN),
    ("minutę", MIN),
    ("h", H),
    ("hr", H),
    ("hour", H),
    ("hours", H),
    ("godz", H),
    ("godzina", H),
    ("godziny", H),
    ("godzin", H),
    ("godzinę", H),
    ("d", DAY),
    ("day", DAY),
    ("days", DAY),
    ("dzień", DAY),
    ("dni", DAY),
    ("dnia", DAY),
    ("doba", DAY),
    ("doby", DAY),
    ("dób", DAY),
    ("week", WEEK),
    ("weeks", WEEK),
    ("wk", WEEK),
    ("tydzień", WEEK),
    ("tygodnie", WEEK),
    ("tygodni", WEEK),
    ("tygodnia", WEEK),
    ("tyg", WEEK),
    ("month", MONTH),
    ("months", MONTH),
    ("miesiąc", MONTH),
    ("miesiące", MONTH),
    ("miesięcy", MONTH),
    ("miesiąca", MONTH),
    ("mies", MONTH),
    ("year", YEAR),
    ("years", YEAR),
    ("yr", YEAR),
    ("rok", YEAR),
    ("roku", YEAR),
    ("lata", YEAR),
    ("lat", YEAR),
    // German (nouns are capitalised: written as they are).
    ("Sekunde", S),
    ("Sekunden", S),
    ("Minute", MIN),
    ("Minuten", MIN),
    ("Std", H),
    ("Stunde", H),
    ("Stunden", H),
    ("Tag", DAY),
    ("Tage", DAY),
    ("Tagen", DAY),
    ("Woche", WEEK),
    ("Wochen", WEEK),
    ("Monat", MONTH),
    ("Monate", MONTH),
    ("Monaten", MONTH),
    ("Jahr", YEAR),
    ("Jahre", YEAR),
    ("Jahren", YEAR),
    ("mm2", MM2),
    ("cm2", CM2),
    ("dm2", DM2),
    ("m2", M2),
    ("km2", KM2),
    ("ha", HA),
    ("ar", ARE),
    ("ary", ARE),
    ("arów", ARE),
    ("mm3", MM3),
    ("cm3", CM3),
    ("dm3", DM3),
    ("m3", M3),
    ("ml", ML),
    ("cl", CL),
    ("dl", DL),
    ("l", L),
    ("L", L),
    ("litr", L),
    ("litry", L),
    ("litrów", L),
    ("gal", GAL),
    ("Liter", L),
    ("mph", MPH),
    ("b", BIT),
    ("bit", BIT),
    ("bits", BIT),
    ("B", BYTE),
    ("byte", BYTE),
    ("bytes", BYTE),
    ("kB", KB),
    ("KB", KB),
    ("MB", MB),
    ("GB", GB),
    ("TB", TB),
    ("KiB", KIB),
    ("MiB", MIB),
    ("GiB", GIB),
    ("TiB", TIB),
    ("kb", KBIT),
    ("Mb", MBIT),
    ("Gb", GBIT),
    ("J", J),
    ("kJ", KJ),
    ("MJ", MJ),
    ("Wh", WH),
    ("kWh", KWH),
    ("MWh", MWH),
    ("kcal", KCAL),
    ("W", W),
    ("kW", KW),
    ("MW", MW),
    ("KM", KM_POWER),
    ("hp", HP),
    ("N", N),
    ("kN", KN),
    ("Pa", PA),
    ("hPa", HPA),
    ("kPa", KPA),
    ("MPa", MPA),
    ("bar", BAR),
    ("Hz", HZ),
    ("kHz", KHZ),
    ("MHz", MHZ),
    ("GHz", GHZ),
    ("K", KELVIN),
    ("C", CELSIUS),
    ("°C", CELSIUS),
    ("degC", CELSIUS),
    ("F", FAHRENHEIT),
    ("°F", FAHRENHEIT),
    ("degF", FAHRENHEIT),
    ("rad", RAD),
    ("deg", DEG),
    ("°", DEG),
];

fn unit_at(index: usize) -> &'static UnitDef {
    &UNITS[index]
}

fn unit_index() -> &'static HashMap<&'static str, usize> {
    static INDEX: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    INDEX.get_or_init(|| ALIASES.iter().copied().collect())
}

/// The unit called `name` ("km", "godz", "°C").
pub fn find_unit(name: &str) -> Option<&'static UnitDef> {
    unit_index().get(name).map(|&i| unit_at(i))
}

/// [`find_unit`], plus units whose names are too common as variable names to be units everywhere
/// — `a` (are) — recognised only right after a number ("5 a") or after `to`.
pub fn find_quantity_unit(name: &str) -> Option<&'static UnitDef> {
    if name == "a" {
        Some(unit_at(ARE))
    } else {
        find_unit(name)
    }
}

/// One factor of a compound unit.
#[derive(Debug, Clone, Copy)]
pub struct UnitFactor {
    pub def: &'static UnitDef,
    pub power: i32,
}

impl PartialEq for UnitFactor {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.def, other.def) && self.power == other.power
    }
}

/// A compound unit: a product of unit powers. Empty = dimensionless.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Unit {
    factors: Vec<UnitFactor>,
}

/// Unit powers saturate at ±2^20, so even absurd input cannot overflow.
fn saturated_power(power: i64) -> i32 {
    const LIMIT: i64 = 1 << 20;
    power.clamp(-LIMIT, LIMIT) as i32
}

fn add_dimension(acc: &mut Dimension, d: &Dimension, power: i32) {
    for (a, x) in acc.iter_mut().zip(d) {
        *a = a.saturating_add(x.saturating_mul(power));
    }
}

/// km², cm³, … replaced by powers of their base unit so they can merge with plain lengths.
fn expand_powers(mut factors: Vec<UnitFactor>) -> Vec<UnitFactor> {
    for f in &mut factors {
        if let Some(of) = f.def.power_of {
            *f = UnitFactor {
                def: unit_at(of),
                power: saturated_power(i64::from(f.def.power) * i64::from(f.power)),
            };
        }
    }
    factors
}

/// Equal units and units of the same dimension merged into the first occurrence.
fn merge_factors(factors: &[UnitFactor]) -> Vec<UnitFactor> {
    let mut out: Vec<UnitFactor> = Vec::new();
    for f in factors {
        match out
            .iter_mut()
            .find(|g| std::ptr::eq(g.def, f.def) || g.def.dimension == f.def.dimension)
        {
            Some(same) => same.power = saturated_power(i64::from(same.power) + i64::from(f.power)),
            None => out.push(*f),
        }
    }
    out.retain(|f| f.power != 0);
    out
}

/// {W, h} → Wh, {kW, h} → kWh, {MW, h} → MWh.
fn compound_alias(factors: &[UnitFactor]) -> Option<UnitFactor> {
    if factors.len() != 2 || factors[0].power != 1 || factors[1].power != 1 {
        return None;
    }
    let (a, b) = (factors[0].def, factors[1].def);
    let hour = unit_at(H);
    [(W, WH), (KW, KWH), (MW, MWH)]
        .into_iter()
        .find_map(|(power, energy)| {
            let p = unit_at(power);
            ((std::ptr::eq(a, p) && std::ptr::eq(b, hour))
                || (std::ptr::eq(a, hour) && std::ptr::eq(b, p)))
            .then(|| UnitFactor {
                def: unit_at(energy),
                power: 1,
            })
        })
}

fn factor_text(def: &UnitDef, power: i32, locale: CalcLocale) -> String {
    let mut s = def.display_symbol(locale).to_string();
    if power != 1 {
        s.push_str(&superscript(power));
    }
    s
}

impl Unit {
    pub fn new(def: &'static UnitDef) -> Self {
        Unit {
            factors: vec![UnitFactor { def, power: 1 }],
        }
    }

    pub fn is_empty(&self) -> bool {
        self.factors.is_empty()
    }

    pub fn factors(&self) -> &[UnitFactor] {
        &self.factors
    }

    /// The sum of the factors' dimensions.
    pub fn dimension(&self) -> Dimension {
        let mut d = NONE;
        for f in &self.factors {
            add_dimension(&mut d, &f.def.dimension, f.power);
        }
        d
    }

    pub fn is_dimensionless(&self) -> bool {
        self.dimension() == NONE
    }

    /// The SI value of one of this unit (the product of factor^power).
    pub fn scale(&self) -> f64 {
        self.factors
            .iter()
            .map(|f| f.def.factor.powf(f64::from(f.power)))
            .product()
    }

    /// The unit when it is a single unit with power 1.
    pub fn single(&self) -> Option<&'static UnitDef> {
        match self.factors.as_slice() {
            [f] if f.power == 1 => Some(f.def),
            _ => None,
        }
    }

    /// "km/h", "m/s²", "kg·m²", "s⁻¹", "°C".
    pub fn to_string(&self, locale: CalcLocale) -> String {
        let numerator: Vec<String> = self
            .factors
            .iter()
            .filter(|f| f.power > 0)
            .map(|f| factor_text(f.def, f.power, locale))
            .collect();
        let denominator: Vec<String> = self
            .factors
            .iter()
            .filter(|f| f.power < 0)
            .map(|f| factor_text(f.def, -f.power, locale))
            .collect();
        if numerator.is_empty() {
            return self
                .factors
                .iter()
                .map(|f| factor_text(f.def, f.power, locale))
                .collect::<Vec<_>>()
                .join("·");
        }
        let mut out = numerator.join("·");
        match denominator.len() {
            0 => {}
            1 => out = format!("{out}/{}", denominator[0]),
            _ => out = format!("{out}/({})", denominator.join("·")),
        }
        out
    }

    fn simplified(factors: Vec<UnitFactor>) -> Unit {
        let mut u = Unit {
            factors: merge_factors(&expand_powers(factors)),
        };
        let d = u.dimension();
        if d == NONE {
            u.factors.clear(); // e.g. mph·h/km: the SI value already holds the plain number
        } else if let Some(alias) = compound_alias(&u.factors) {
            u.factors = vec![alias];
        } else if u.factors.len() >= 3
            && let Some(derived) = [N, J, W, PA]
                .into_iter()
                .find(|&i| unit_at(i).dimension == d)
        {
            u.factors = vec![UnitFactor {
                def: unit_at(derived),
                power: 1,
            }];
        }
        u
    }

    /// The simplified product: equal units and units of the same dimension merge into the first
    /// (km·m → km², h⁻¹·min → dimensionless), W·h → Wh, and products of three or more factors that
    /// form a force, energy, power or pressure become N, J, W, Pa.
    pub fn product(a: &Unit, b: &Unit) -> Unit {
        Unit::simplified(a.factors.iter().chain(&b.factors).copied().collect())
    }

    pub fn quotient(a: &Unit, b: &Unit) -> Unit {
        let mut factors = a.factors.clone();
        factors.extend(b.factors.iter().map(|f| UnitFactor {
            def: f.def,
            power: saturated_power(-i64::from(f.power)),
        }));
        Unit::simplified(factors)
    }

    /// The unit raised to an integer power (simplified); powers saturate at ±2^20.
    pub fn power(&self, n: i32) -> Unit {
        if n == 1 || self.is_empty() {
            return self.clone();
        }
        let factors = self
            .factors
            .iter()
            .map(|f| UnitFactor {
                def: f.def,
                power: saturated_power(i64::from(f.power) * i64::from(n)),
            })
            .collect();
        Unit::simplified(factors)
    }

    /// The n-th root, when every power is divisible by n (m² → m, km² → km); otherwise when the
    /// dimension is, with areas and volumes written as powers of metres (ha → 100 m, l → 0,1 m).
    pub fn root(&self, n: i32) -> Option<Unit> {
        if n <= 0 {
            return None;
        }
        let divided = |factors: Vec<UnitFactor>| -> Option<Unit> {
            let mut factors = factors;
            for f in &mut factors {
                if f.power % n != 0 {
                    return None;
                }
                f.power /= n;
            }
            Some(Unit::simplified(factors))
        };
        let expanded = expand_powers(self.factors.clone());
        if let Some(root) = divided(expanded.clone()) {
            return Some(root);
        }
        let in_metres = expanded
            .into_iter()
            .map(|f| match f.def.dimension {
                [k, 0, 0, 0, 0, 0] if k > 1 => UnitFactor {
                    def: unit_at(M),
                    power: saturated_power(i64::from(k) * i64::from(f.power)),
                },
                _ => f,
            })
            .collect::<Vec<_>>();
        divided(merge_factors(&in_metres))
    }
}

/// The superscript form of an integer exponent: 2 → "²", -1 → "⁻¹".
pub fn superscript(n: i32) -> String {
    const DIGITS: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    n.to_string()
        .chars()
        .map(|c| {
            if c == '-' {
                '\u{207B}'
            } else {
                DIGITS[(c as u8 - b'0') as usize]
            }
        })
        .collect()
}
