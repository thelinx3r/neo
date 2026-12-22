//! Parameters: what a setting is (its [`ParamSpec`]) and what it holds (a [`Value`]).
//!
//! Every genesis node declares its settings with a [`ParamSpec`]; every composite node declares
//! its *macros* (the knobs a higher level can turn) the same way. A value travels along a path
//! (an [`crate::Edge`]) as a [`crate::Binding`]: a constant, or a link to a macro of the parent.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// What a number measures. It decides how the value is shown and whether it scales with the
/// document (a length in pixels is divided by the preview reduction, like PhotoCraft's `px`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Unit {
    /// A level, factor or count: the same at any image size.
    #[default]
    None,
    /// A length in document pixels (a radius, distance, offset or size).
    Px,
    /// An angle in degrees.
    Degrees,
    /// Photographic stops (exposure value).
    Ev,
    /// A fraction shown as a percentage (0.25 shows as 25%).
    Percent,
}

impl Unit {
    fn is_none(&self) -> bool {
        *self == Unit::None
    }

    /// The suffix shown after a value.
    pub fn suffix(self) -> &'static str {
        match self {
            Unit::None => "",
            Unit::Px => " px",
            Unit::Degrees => "°",
            Unit::Ev => " EV",
            Unit::Percent => "%",
        }
    }
}

/// How a slider maps its travel onto the range.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Scale {
    /// Even steps.
    #[default]
    Linear,
    /// Even ratios (gamma, sizes spanning orders of magnitude). Needs `min > 0`.
    Log,
}

impl Scale {
    fn is_linear(&self) -> bool {
        *self == Scale::Linear
    }
}

/// The kind of a setting, with its domain and default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ParamKind {
    /// A real number in `min..=max`.
    Number {
        min: f64,
        max: f64,
        default: f64,
        #[serde(default, skip_serializing_if = "Unit::is_none")]
        unit: Unit,
        #[serde(default, skip_serializing_if = "Scale::is_linear")]
        scale: Scale,
    },
    /// A whole number in `min..=max`.
    Int {
        min: i64,
        max: i64,
        default: i64,
        #[serde(default, skip_serializing_if = "Unit::is_none")]
        unit: Unit,
    },
    /// A switch.
    Bool { default: bool },
    /// One of a fixed list of options.
    Choice { options: Vec<String>, default: String },
    /// A colour, as non-linear sRGB components in `0..=1`.
    Color { default: [f32; 3] },
}

/// One declared setting.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamSpec {
    /// Stable key, `[a-z0-9_]`, unique within its node.
    pub key: String,
    /// Label shown to people (English; the translation key).
    pub name: String,
    #[serde(flatten)]
    pub kind: ParamKind,
    /// One-line explanation shown on hover.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub help: String,
    /// Where a macro sits among its node's controls ("Blocks", "Detail", "Colour"); empty for
    /// the main ones.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
}

impl ParamSpec {
    /// A number setting.
    pub fn number(key: &str, name: &str, min: f64, max: f64, default: f64) -> Self {
        Self::of(key, name, ParamKind::Number { min, max, default, unit: Unit::None, scale: Scale::Linear })
    }

    /// A whole-number setting.
    pub fn int(key: &str, name: &str, min: i64, max: i64, default: i64) -> Self {
        Self::of(key, name, ParamKind::Int { min, max, default, unit: Unit::None })
    }

    /// A switch.
    pub fn boolean(key: &str, name: &str, default: bool) -> Self {
        Self::of(key, name, ParamKind::Bool { default })
    }

    /// A list of options; the first is the default.
    pub fn choice(key: &str, name: &str, options: &[&str]) -> Self {
        let options: Vec<String> = options.iter().map(|s| (*s).to_owned()).collect();
        let default = options.first().cloned().unwrap_or_default();
        Self::of(key, name, ParamKind::Choice { options, default })
    }

    /// A colour.
    pub fn color(key: &str, name: &str, default: [f32; 3]) -> Self {
        Self::of(key, name, ParamKind::Color { default })
    }

    fn of(key: &str, name: &str, kind: ParamKind) -> Self {
        Self { key: key.to_owned(), name: name.to_owned(), kind, help: String::new(), group: String::new() }
    }

    /// Sets the unit of a number or int.
    #[must_use]
    pub fn unit(mut self, u: Unit) -> Self {
        match &mut self.kind {
            ParamKind::Number { unit, .. } | ParamKind::Int { unit, .. } => *unit = u,
            _ => {}
        }
        self
    }

    /// Makes a number slider logarithmic.
    #[must_use]
    pub fn log(mut self) -> Self {
        if let ParamKind::Number { scale, .. } = &mut self.kind {
            *scale = Scale::Log;
        }
        self
    }

    /// Adds the hover help.
    #[must_use]
    pub fn help(mut self, text: &str) -> Self {
        text.clone_into(&mut self.help);
        self
    }

    /// The default value.
    pub fn default_value(&self) -> Value {
        match &self.kind {
            ParamKind::Number { default, .. } => Value::Num(*default),
            ParamKind::Int { default, .. } => Value::Num(*default as f64),
            ParamKind::Bool { default } => Value::Bool(*default),
            ParamKind::Choice { default, .. } => Value::Text(default.clone()),
            ParamKind::Color { default } => Value::Color(*default),
        }
    }

    /// The unit of a number or int (none for other kinds).
    pub fn unit_of(&self) -> Unit {
        match &self.kind {
            ParamKind::Number { unit, .. } | ParamKind::Int { unit, .. } => *unit,
            _ => Unit::None,
        }
    }

    /// `(min, max)` of a number or int.
    pub fn range(&self) -> Option<(f64, f64)> {
        match &self.kind {
            ParamKind::Number { min, max, .. } => Some((*min, *max)),
            ParamKind::Int { min, max, .. } => Some((*min as f64, *max as f64)),
            _ => None,
        }
    }

    /// The unit's suffix (empty for a setting without one).
    pub fn kind_unit(&self) -> &'static str {
        match &self.kind {
            ParamKind::Number { unit, .. } | ParamKind::Int { unit, .. } => unit.suffix(),
            _ => "",
        }
    }

    /// Whether this is a number or a whole number (what a macro can sweep between two ends).
    pub fn is_linkable(&self) -> bool {
        matches!(self.kind, ParamKind::Number { .. } | ParamKind::Int { .. })
    }

    /// Whether this setting can follow the macro `m`: numbers follow numbers; a switch, a choice
    /// or a colour follows a macro of its own kind, whose value it takes as it is.
    pub fn can_follow(&self, m: &ParamSpec) -> bool {
        match (&self.kind, &m.kind) {
            (ParamKind::Bool { .. }, ParamKind::Bool { .. }) | (ParamKind::Color { .. }, ParamKind::Color { .. }) => true,
            (ParamKind::Choice { options: a, .. }, ParamKind::Choice { options: b, .. }) => a == b,
            _ => self.is_linkable() && m.is_linkable(),
        }
    }

    /// The same setting with another default (brought into its domain; a value of the wrong type
    /// changes nothing).
    #[must_use]
    pub fn with_default(mut self, v: &Value) -> Self {
        if let Ok(v) = self.coerce(v) {
            match (&mut self.kind, v) {
                (ParamKind::Number { default, .. }, Value::Num(x)) => *default = x,
                (ParamKind::Int { default, .. }, Value::Num(x)) => *default = x.round() as i64,
                (ParamKind::Bool { default }, Value::Bool(b)) => *default = b,
                (ParamKind::Choice { default, .. }, Value::Text(t)) => *default = t,
                (ParamKind::Color { default }, Value::Color(c)) => *default = c,
                _ => {}
            }
        }
        self
    }

    /// Puts the setting in a group of controls.
    #[must_use]
    pub fn in_group(mut self, group: &str) -> Self {
        group.clone_into(&mut self.group);
        self
    }

    /// Brings `v` into this setting's domain: numbers are clamped (whole numbers rounded),
    /// colours clamped to `0..=1`. A value of the wrong type, or an unknown option, is an error.
    pub fn coerce(&self, v: &Value) -> Result<Value, String> {
        match (&self.kind, v) {
            (ParamKind::Number { min, max, .. }, Value::Num(x)) if x.is_finite() => Ok(Value::Num(x.clamp(*min, *max))),
            (ParamKind::Int { min, max, .. }, Value::Num(x)) if x.is_finite() => Ok(Value::Num(x.round().clamp(*min as f64, *max as f64))),
            (ParamKind::Number { .. } | ParamKind::Int { .. }, Value::Num(_)) => Err(format!("`{}` must be a finite number", self.key)),
            (ParamKind::Number { .. } | ParamKind::Int { .. }, Value::Bool(b)) => {
                // A switch read as a number is 0 or 1, which is what a person typing it means.
                self.coerce(&Value::Num(if *b { 1.0 } else { 0.0 }))
            }
            (ParamKind::Bool { .. }, Value::Bool(b)) => Ok(Value::Bool(*b)),
            (ParamKind::Bool { .. }, Value::Num(x)) => Ok(Value::Bool(*x >= 0.5)),
            (ParamKind::Choice { options, .. }, Value::Text(s)) => {
                if options.iter().any(|o| o == s) {
                    Ok(Value::Text(s.clone()))
                } else {
                    Err(format!("`{}` has no option {s:?} (options: {})", self.key, options.join(", ")))
                }
            }
            (ParamKind::Choice { options, .. }, Value::Num(x)) if x.is_finite() => {
                // An index picks an option, so a macro can sweep a choice.
                let last = options.len().saturating_sub(1);
                let i = (x.round().max(0.0) as usize).min(last);
                Ok(Value::Text(options.get(i).cloned().unwrap_or_default()))
            }
            (ParamKind::Color { .. }, Value::Color(c)) => Ok(Value::Color(c.map(|x| if x.is_finite() { x.clamp(0.0, 1.0) } else { 0.0 }))),
            (_, other) => Err(format!("`{}` cannot take {}", self.key, other.type_name())),
        }
    }

    /// Maps a slider position `t` in `0..=1` onto the range (honouring a log scale).
    pub fn from_unit(&self, t: f64) -> Option<f64> {
        let t = t.clamp(0.0, 1.0);
        match &self.kind {
            ParamKind::Number { min, max, scale: Scale::Log, .. } if *min > 0.0 => Some((min.ln() + (max.ln() - min.ln()) * t).exp()),
            ParamKind::Number { min, max, .. } => Some(min + (max - min) * t),
            ParamKind::Int { min, max, .. } => Some((*min as f64 + (*max - *min) as f64 * t).round()),
            _ => None,
        }
    }

    /// The slider position of value `x` (inverse of [`ParamSpec::from_unit`]).
    pub fn to_unit(&self, x: f64) -> Option<f64> {
        let (lo, hi) = self.range()?;
        if hi <= lo {
            return Some(0.0);
        }
        let t = match &self.kind {
            ParamKind::Number { scale: Scale::Log, .. } if lo > 0.0 && x > 0.0 => (x.ln() - lo.ln()) / (hi.ln() - lo.ln()),
            _ => (x - lo) / (hi - lo),
        };
        Some(t.clamp(0.0, 1.0))
    }
}

/// A setting's value.
///
/// Serialised without a tag so files stay readable: `true`, `30`, `"xor"`, `[1, 0.5, 0]`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Value {
    Bool(bool),
    Num(f64),
    Text(String),
    Color([f32; 3]),
}

/// Reads a [`Value`] by the shape of the data (what `#[serde(untagged)]` would do, without
/// buffering every value first: loading a large graph, or a plug-in payload, stays fast).
pub(crate) struct ValueVisitor;

impl<'de> serde::de::Visitor<'de> for ValueVisitor {
    type Value = Value;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a switch, a number, text or a colour [r, g, b]")
    }
    fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<Value, E> {
        Ok(Value::Bool(v))
    }
    fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Value, E> {
        Ok(Value::Num(v))
    }
    fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Value, E> {
        Ok(Value::Num(v as f64))
    }
    fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Value, E> {
        Ok(Value::Num(v as f64))
    }
    fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Value, E> {
        Ok(Value::Text(v.to_owned()))
    }
    fn visit_string<E: serde::de::Error>(self, v: String) -> Result<Value, E> {
        Ok(Value::Text(v))
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut c = [0.0f32; 3];
        for (i, slot) in c.iter_mut().enumerate() {
            *slot = seq.next_element()?.ok_or_else(|| serde::de::Error::invalid_length(i, &self))?;
        }
        if seq.next_element::<serde::de::IgnoredAny>()?.is_some() {
            return Err(serde::de::Error::invalid_length(4, &self));
        }
        Ok(Value::Color(c))
    }
}

impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(ValueVisitor)
    }
}

impl Value {
    /// The value as a number (a switch is 0 or 1).
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Num(x) => Some(*x),
            Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            _ => None,
        }
    }

    fn type_name(&self) -> &'static str {
        match self {
            Value::Bool(_) => "a switch",
            Value::Num(_) => "a number",
            Value::Text(_) => "text",
            Value::Color(_) => "a colour",
        }
    }

    /// Writes a stable byte form of the value into `h` (for cache keys).
    pub fn hash_into(&self, h: &mut crate::hash::Fnv) {
        match self {
            Value::Bool(b) => h.write(&[1, u8::from(*b)]),
            Value::Num(x) => {
                h.write(&[2]);
                h.write(&x.to_bits().to_le_bytes());
            }
            Value::Text(s) => {
                h.write(&[3]);
                h.write(s.as_bytes());
                h.write(&[0]);
            }
            Value::Color(c) => {
                h.write(&[4]);
                for x in c {
                    h.write(&x.to_bits().to_le_bytes());
                }
            }
        }
    }
}

/// Resolved settings of one node, by key. Every declared key is present after resolution.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Params(pub BTreeMap<String, Value>);

impl Params {
    /// The defaults of `specs`.
    pub fn defaults(specs: &[ParamSpec]) -> Self {
        Self(specs.iter().map(|s| (s.key.clone(), s.default_value())).collect())
    }

    /// A number (0 when missing or not a number: resolution fills every key, so a miss is a bug
    /// in the caller, and a neutral value is the safest answer for pixels).
    pub fn num(&self, key: &str) -> f64 {
        self.0.get(key).and_then(Value::as_f64).unwrap_or(0.0)
    }

    /// A number as `f32`.
    pub fn f(&self, key: &str) -> f32 {
        self.num(key) as f32
    }

    /// A whole number.
    pub fn int(&self, key: &str) -> i64 {
        self.num(key).round() as i64
    }

    /// A switch.
    pub fn flag(&self, key: &str) -> bool {
        matches!(self.0.get(key), Some(Value::Bool(true))) || matches!(self.0.get(key), Some(Value::Num(x)) if *x >= 0.5)
    }

    /// A choice (empty when missing).
    pub fn text(&self, key: &str) -> &str {
        match self.0.get(key) {
            Some(Value::Text(s)) => s,
            _ => "",
        }
    }

    /// A colour (black when missing).
    pub fn color(&self, key: &str) -> [f32; 3] {
        match self.0.get(key) {
            Some(Value::Color(c)) => *c,
            _ => [0.0; 3],
        }
    }

    /// Sets a value.
    pub fn set(&mut self, key: &str, v: Value) {
        self.0.insert(key.to_owned(), v);
    }

    /// A stable hash of every key and value.
    pub fn fingerprint(&self) -> u64 {
        let mut h = crate::hash::Fnv::new();
        for (k, v) in &self.0 {
            h.write(k.as_bytes());
            h.write(&[0xff]);
            v.hash_into(&mut h);
        }
        h.finish()
    }
}

/// Checks a key: 1-48 characters of `a-z 0-9 _`, starting with a letter.
pub fn valid_key(k: &str) -> bool {
    (1..=48).contains(&k.len())
        && k.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
        && k.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coercion_keeps_values_inside_the_domain() {
        let s = ParamSpec::number("radius", "Radius", 0.0, 50.0, 4.0);
        assert_eq!(s.coerce(&Value::Num(80.0)), Ok(Value::Num(50.0)));
        assert!(s.coerce(&Value::Num(f64::NAN)).is_err());
        assert!(s.coerce(&Value::Text("x".into())).is_err());
        let c = ParamSpec::choice("mode", "Mode", &["xor", "and"]);
        assert_eq!(c.coerce(&Value::Num(7.0)), Ok(Value::Text("and".into())));
        assert!(c.coerce(&Value::Text("nope".into())).is_err());
    }

    #[test]
    fn log_slider_round_trips() {
        let s = ParamSpec::number("gamma", "Gamma", 0.1, 10.0, 1.0).log();
        let mid = s.from_unit(0.5).unwrap_or_default();
        assert!((mid - 1.0).abs() < 1e-9, "the middle of a 0.1..10 log slider is 1");
        let back = s.to_unit(mid).unwrap_or_default();
        assert!((back - 0.5).abs() < 1e-9);
    }

    #[test]
    fn values_read_from_compact_json() {
        let p: BTreeMap<String, Value> = serde_json::from_str(r#"{"a":true,"b":2.5,"c":"xor","d":[1,0.5,0]}"#).unwrap_or_default();
        assert_eq!(p.get("a"), Some(&Value::Bool(true)));
        assert_eq!(p.get("b"), Some(&Value::Num(2.5)));
        assert_eq!(p.get("c"), Some(&Value::Text("xor".into())));
        assert_eq!(p.get("d"), Some(&Value::Color([1.0, 0.5, 0.0])));
    }
}
