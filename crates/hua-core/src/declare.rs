//! Definition language v0 (P3.7, DECISIONS D52).
//!
//! A data-only way to declare a new matter row: a name, a kind from the fixed
//! list of `KIND_*` processors, and numeric constants. The language has no
//! loops, no expressions and no engine access. A declaration either validates
//! into a [`Declared`] row or is refused with a reason; nothing is partially
//! applied. Declared rows are not yet placed in the world's table (that is the
//! next rung); this module only decides what a declaration means.
//!
//! Format: one `key = value` per line. `#` starts a comment. Unknown keys and
//! duplicate keys are refused. Required keys: `name`, `kind`.

use crate::blocks::{
    KIND_COUNTER, KIND_DISPLAY, KIND_FIRE, KIND_GAS, KIND_GATE, KIND_LAMP, KIND_LATCH, KIND_LIQUID,
    KIND_NOT, KIND_REGISTER, KIND_SIGNAL, KIND_SOLID,
};

/// A validated declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declared {
    pub name: String,
    pub kind: u8,
    pub solid: bool,
    pub opaque: bool,
    pub hardness: u8,
    pub conductivity: u8,
    pub heat_capacity: u8,
    pub emissive: u8,
    pub flammable: u8,
}

/// Why a declaration was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeclareError {
    /// A line that is not `key = value`, with its 1-based line number.
    Syntax(usize),
    /// A key the language does not define.
    UnknownKey(String),
    /// A key given twice.
    DuplicateKey(String),
    /// A required key missing.
    Missing(&'static str),
    /// A kind name that is not one of the fixed processors.
    UnknownKind(String),
    /// A value outside its range, or not a number or boolean where one is required.
    BadValue(&'static str),
    /// The name is empty or contains characters outside letters, digits, `-` and `_`.
    BadName,
}

/// The kind names the language accepts, mapped to the fixed processors.
pub fn kind_by_name(name: &str) -> Option<u8> {
    Some(match name {
        "solid" => KIND_SOLID,
        "liquid" => KIND_LIQUID,
        "gas" => KIND_GAS,
        "fire" => KIND_FIRE,
        "signal" => KIND_SIGNAL,
        "lamp" => KIND_LAMP,
        "gate" => KIND_GATE,
        "latch" => KIND_LATCH,
        "counter" => KIND_COUNTER,
        "not" => KIND_NOT,
        "display" => KIND_DISPLAY,
        "register" => KIND_REGISTER,
        _ => return None,
    })
}

fn parse_u8(value: &str, max: u32, key: &'static str) -> Result<u8, DeclareError> {
    let n: u32 = value.parse().map_err(|_| DeclareError::BadValue(key))?;
    if n > max {
        return Err(DeclareError::BadValue(key));
    }
    Ok(n as u8)
}

fn parse_bool(value: &str, key: &'static str) -> Result<bool, DeclareError> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(DeclareError::BadValue(key)),
    }
}

/// Parse and validate one declaration.
pub fn declare(source: &str) -> Result<Declared, DeclareError> {
    let mut name: Option<String> = None;
    let mut kind: Option<u8> = None;
    let mut solid: Option<bool> = None;
    let mut opaque: Option<bool> = None;
    let mut hardness: Option<u8> = None;
    let mut conductivity: Option<u8> = None;
    let mut heat_capacity: Option<u8> = None;
    let mut emissive: Option<u8> = None;
    let mut flammable: Option<u8> = None;
    let mut seen: Vec<String> = Vec::new();

    for (i, raw) in source.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(DeclareError::Syntax(i + 1));
        };
        let key = key.trim();
        let value = value.trim();
        if seen.iter().any(|k| k == key) {
            return Err(DeclareError::DuplicateKey(key.to_string()));
        }
        seen.push(key.to_string());
        match key {
            "name" => name = Some(value.to_string()),
            "kind" => {
                kind = Some(kind_by_name(value).ok_or_else(|| DeclareError::UnknownKind(value.to_string()))?)
            }
            "solid" => solid = Some(parse_bool(value, "solid")?),
            "opaque" => opaque = Some(parse_bool(value, "opaque")?),
            "hardness" => hardness = Some(parse_u8(value, 255, "hardness")?),
            "conductivity" => conductivity = Some(parse_u8(value, 255, "conductivity")?),
            "heat_capacity" => {
                let v = parse_u8(value, 255, "heat_capacity")?;
                if v == 0 {
                    return Err(DeclareError::BadValue("heat_capacity"));
                }
                heat_capacity = Some(v);
            }
            "emissive" => emissive = Some(parse_u8(value, 15, "emissive")?),
            "flammable" => flammable = Some(parse_u8(value, 255, "flammable")?),
            other => return Err(DeclareError::UnknownKey(other.to_string())),
        }
    }

    let name = name.ok_or(DeclareError::Missing("name"))?;
    let kind = kind.ok_or(DeclareError::Missing("kind"))?;
    if name.is_empty()
        || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(DeclareError::BadName);
    }

    Ok(Declared {
        name,
        kind,
        solid: solid.unwrap_or(kind == KIND_SOLID),
        opaque: opaque.unwrap_or(kind == KIND_SOLID),
        hardness: hardness.unwrap_or(0),
        conductivity: conductivity.unwrap_or(0),
        heat_capacity: heat_capacity.unwrap_or(128),
        emissive: emissive.unwrap_or(0),
        flammable: flammable.unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_declared_solid_loads_with_its_constants() {
        let d = declare("name = basalt-slab\nkind = solid\nhardness = 90\nconductivity = 60\nheat_capacity = 128\n").unwrap();
        assert_eq!(d.name, "basalt-slab");
        assert_eq!(d.kind, KIND_SOLID);
        assert!(d.solid && d.opaque);
        assert_eq!((d.hardness, d.conductivity, d.heat_capacity), (90, 60, 128));
    }

    #[test]
    fn every_kind_name_maps_to_its_processor() {
        for (name, kind) in [
            ("solid", KIND_SOLID),
            ("liquid", KIND_LIQUID),
            ("gas", KIND_GAS),
            ("fire", KIND_FIRE),
            ("signal", KIND_SIGNAL),
            ("lamp", KIND_LAMP),
            ("gate", KIND_GATE),
            ("latch", KIND_LATCH),
            ("counter", KIND_COUNTER),
            ("not", KIND_NOT),
            ("display", KIND_DISPLAY),
            ("register", KIND_REGISTER),
        ] {
            let d = declare(&format!("name = probe\nkind = {name}\n")).unwrap();
            assert_eq!(d.kind, kind, "{name}");
        }
    }

    #[test]
    fn an_unknown_kind_is_refused() {
        let e = declare("name = x\nkind = plasma\n").unwrap_err();
        assert_eq!(e, DeclareError::UnknownKind("plasma".into()));
    }

    #[test]
    fn a_missing_name_or_kind_is_refused() {
        assert_eq!(declare("kind = solid\n").unwrap_err(), DeclareError::Missing("name"));
        assert_eq!(declare("name = x\n").unwrap_err(), DeclareError::Missing("kind"));
    }

    #[test]
    fn unknown_and_duplicate_keys_are_refused() {
        assert_eq!(
            declare("name = x\nkind = solid\nmelt = 1500\n").unwrap_err(),
            DeclareError::UnknownKey("melt".into())
        );
        assert_eq!(
            declare("name = x\nname = y\nkind = solid\n").unwrap_err(),
            DeclareError::DuplicateKey("name".into())
        );
    }

    #[test]
    fn out_of_range_values_are_refused_not_clamped() {
        assert_eq!(declare("name = x\nkind = solid\nemissive = 16\n").unwrap_err(), DeclareError::BadValue("emissive"));
        assert_eq!(declare("name = x\nkind = solid\nheat_capacity = 0\n").unwrap_err(), DeclareError::BadValue("heat_capacity"));
        assert_eq!(declare("name = x\nkind = solid\nhardness = 256\n").unwrap_err(), DeclareError::BadValue("hardness"));
        assert_eq!(declare("name = x\nkind = solid\nopaque = yes\n").unwrap_err(), DeclareError::BadValue("opaque"));
    }

    #[test]
    fn a_line_without_equals_is_a_syntax_error_with_its_line() {
        assert_eq!(declare("name = x\nkind solid\n").unwrap_err(), DeclareError::Syntax(2));
    }

    #[test]
    fn bad_names_are_refused() {
        assert_eq!(declare("name = \nkind = solid\n").unwrap_err(), DeclareError::BadName);
        assert_eq!(declare("name = a b\nkind = solid\n").unwrap_err(), DeclareError::BadName);
    }

    #[test]
    fn comments_and_blank_lines_are_ignored() {
        let d = declare("# a row\n\nname = x # inline\nkind = gas\n").unwrap();
        assert_eq!((d.name.as_str(), d.kind), ("x", KIND_GAS));
    }
}
