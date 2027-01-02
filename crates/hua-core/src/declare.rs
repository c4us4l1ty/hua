//! Definition language v0 (P3.7, DECISIONS D52).
//!
//! A data-only way to declare a new matter row: a name, a kind from the fixed
//! list of `KIND_*` processors, and numeric constants. The language has no
//! loops, no expressions and no engine access. A declaration either validates
//! into a [`Declared`] row or is refused with a reason; nothing is partially
//! applied. `World::declare_matter` is the boundary that registers a validated
//! row; this module only decides what a declaration means and converts it to a
//! behavior row.
//!
//! Format: one `key = value` per line. `#` starts a comment. Unknown keys and
//! duplicate keys are refused. Required keys: `name`, `kind`.

use crate::blocks::{
    KIND_COUNTER, KIND_DISPLAY, KIND_FIRE, KIND_GAS, KIND_GATE, KIND_LAMP, KIND_LATCH, KIND_LIQUID,
    KIND_NOT, KIND_REGISTER, KIND_PROGRAM, KIND_SELECT, KIND_SIGNAL, KIND_SOLID, Mat, PhysicalMat,
};

/// The constrained V10 process table. Entries are indexed by
/// `(control << 2) | (input_a << 1) | input_b`, in 000..111 order.
/// Opcode 0 drives low, 1 drives high, and 2 holds the previous output bit.
/// There are no expressions, instructions, engine calls, or dynamic code paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Program {
    entries: [u8; 8],
}

impl Program {
    pub fn parse(source: &str) -> Result<Self, DeclareError> {
        let parts: Vec<&str> = source.split(',').collect();
        if parts.len() != 8 {
            return Err(DeclareError::BadValue("table"));
        }
        let mut entries = [0u8; 8];
        for (index, part) in parts.iter().enumerate() {
            let text = part.trim();
            if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(DeclareError::BadValue("table"));
            }
            let value = text.parse::<u8>().map_err(|_| DeclareError::BadValue("table"))?;
            if value > 2 {
                return Err(DeclareError::BadValue("table"));
            }
            entries[index] = value;
        }
        Ok(Self { entries })
    }

    pub fn canonical(&self) -> String {
        self.entries.iter().map(u8::to_string).collect::<Vec<_>>().join(",")
    }

    /// Evaluate one row of the table. An invalid internal opcode fails closed
    /// to low; validated declarations can only contain 0, 1, or 2.
    pub fn evaluate(&self, control: bool, input_a: bool, input_b: bool, current: bool) -> u8 {
        let index = ((control as usize) << 2) | ((input_a as usize) << 1) | input_b as usize;
        match self.entries[index] {
            0 => 0,
            1 => 1,
            2 => u8::from(current),
            _ => 0,
        }
    }
}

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
    /// V10 truth table, present only for `kind = program`. Keeping it beside
    /// the validated source lets the world persist and hash it without putting
    /// owned data into the copyable `Mat` behavior row.
    pub program: Option<Program>,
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
    /// A declaration with this name is already registered in the world.
    DuplicateName(String),
    /// The byte-id material table is full; nothing was appended.
    TableFull,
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
        "select" | "mux" => KIND_SELECT,
        "program" => KIND_PROGRAM,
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
    let mut table: Option<String> = None;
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
            "table" => table = Some(value.to_string()),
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
    let program = match (kind, table) {
        (KIND_PROGRAM, Some(raw)) => Some(Program::parse(&raw)?),
        (KIND_PROGRAM, None) => return Err(DeclareError::Missing("table")),
        (_, Some(_)) => return Err(DeclareError::BadValue("table")),
        (_, None) => None,
    };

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
        program,
    })
}

/// Whether a name is already owned by the built-in material namespace.
///
/// `Mat` deliberately has no display-name field (D19); these are declaration
/// namespace reservations, not new behavior data. The stable id names are
/// included alongside the single-token names used by the client palette, so a
/// new row cannot make a built-in name ambiguous.
pub fn is_builtin_name(name: &str) -> bool {
    const NAMES: &[&str] = &[
        "air", "void", "stone", "dirt", "soil", "grass", "turf", "sand",
        "water", "log", "wood", "leaves", "coal", "iron", "gold", "planks",
        "cobble", "brick", "glass", "ice", "lava", "fire", "steam", "gravel",
        "bedrock", "tallgrass", "seed", "plant1", "plant2", "ash", "snow",
        "signal", "pulse", "lamp", "gate", "latch", "counter", "not",
        "inverter", "display", "register", "select", "mux",
    ];
    NAMES.contains(&name)
}

/// The fixed processor name for a `KIND_*` value.
pub fn kind_name(kind: u8) -> Option<&'static str> {
    Some(match kind {
        KIND_SOLID => "solid",
        KIND_LIQUID => "liquid",
        KIND_GAS => "gas",
        KIND_FIRE => "fire",
        KIND_SIGNAL => "signal",
        KIND_LAMP => "lamp",
        KIND_GATE => "gate",
        KIND_LATCH => "latch",
        KIND_COUNTER => "counter",
        KIND_NOT => "not",
        KIND_DISPLAY => "display",
        KIND_REGISTER => "register",
        KIND_SELECT => "select",
        KIND_PROGRAM => "program",
        _ => return None,
    })
}

impl Declared {
    /// Canonical, explicitly-valued source for persistence and hashing. All
    /// fields are written, so loading cannot depend on parser defaults or on
    /// the formatting of the original authoring text.
    pub fn canonical_source(&self) -> String {
        let kind = kind_name(self.kind).expect("Declared kind is validated");
        let mut source = format!(
            "name = {}\nkind = {}\nsolid = {}\nopaque = {}\nhardness = {}\nconductivity = {}\nheat_capacity = {}\nemissive = {}\nflammable = {}\n",
            self.name,
            kind,
            self.solid,
            self.opaque,
            self.hardness,
            self.conductivity,
            self.heat_capacity,
            self.emissive,
            self.flammable,
        );
        if let Some(program) = self.program {
            source.push_str(&format!("table = {}\n", program.canonical()));
        }
        source
    }

    /// Convert validated author data into the ordinary behavior row used by
    /// every processor. No SI value is invented here: all six physical
    /// quantities remain `Unknown`, so the heat solver refuses an exchange
    /// rather than silently assigning a convenient bulk material. Gameplay
    /// constants are declaration defaults/author input, not measurements.
    /// Transition, source and growth targets stay unset until a later
    /// declaration language explicitly supplies them.
    pub fn to_mat(&self) -> Mat {
        let liquid = self.kind == KIND_LIQUID;
        Mat {
            solid: self.solid,
            opaque: self.opaque,
            blend: matches!(self.kind, KIND_LIQUID | KIND_GAS | KIND_FIRE | KIND_LAMP),
            liquid,
            kind: self.kind,
            flammable: self.flammable,
            emissive: self.emissive,
            hardness: self.hardness,
            conductivity: self.conductivity,
            heat_capacity: self.heat_capacity,
            melt: 0,
            melt_to: 0,
            boil: 0,
            boil_to: 0,
            freeze: 0,
            freeze_to: 0,
            source_k: 0,
            spawn_k: 0,
            flow_period: if liquid { 1 } else { 0 },
            spread: if liquid { 6 } else { 0 },
            gravity: false,
            plant: false,
            decay_period: 0,
            decay_to: 0,
            soil_bonus: 0,
            seed_period: 0,
            seed_cost: 0,
            dispersal_gravity: false,
            physical: PhysicalMat::unknown(),
        }
    }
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
            ("select", KIND_SELECT),
            ("program", KIND_PROGRAM),
        ] {
            let table = if kind == KIND_PROGRAM { "\ntable = 0,1,1,0,1,0,0,1" } else { "" };
            let d = declare(&format!("name = probe\nkind = {name}{table}\n")).unwrap();
            assert_eq!(d.kind, kind, "{name}");
        }
    }

    #[test]
    fn an_unknown_kind_is_refused() {
        let e = declare("name = x\nkind = plasma\n").unwrap_err();
        assert_eq!(e, DeclareError::UnknownKind("plasma".into()));
        let alias = declare("name = x\nkind = mux\n").unwrap();
        assert_eq!(alias.kind, KIND_SELECT);
        assert!(alias.canonical_source().contains("kind = select\n"),
            "mux is an authoring alias; select is the canonical persisted kind");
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
    #[test]
    fn a_registered_row_does_not_invent_si_physics() {
        let d = declare("name = unknown-bulk\nkind = solid\nsolid = true\nopaque = true\n").unwrap();
        let m = d.to_mat();
        let quantities = [
            m.physical.density_kg_m3,
            m.physical.specific_heat_j_kg_k,
            m.physical.thermal_conductivity_w_m_k,
            m.physical.emissivity,
            m.physical.latent_fusion_j_kg,
            m.physical.latent_vaporisation_j_kg,
        ];
        for q in quantities {
            assert!(matches!(q.prov(), crate::physics::Prov::Unknown));
            assert!(q.value().is_nan());
        }
        assert_eq!(m.kind, KIND_SOLID);
        assert!(m.solid && m.opaque);
        assert_eq!((m.melt, m.boil, m.freeze, m.source_k), (0, 0, 0, 0));
    }

    #[test]
    fn built_in_names_are_reserved_by_the_declaration_namespace() {
        for name in ["air", "stone", "water", "wood", "pulse", "inverter", "register", "select", "mux"] {
            assert!(is_builtin_name(name), "{name} must not become ambiguous");
        }
        assert!(!is_builtin_name("basalt-slab"));
    }

    #[test]
    fn canonical_source_preserves_the_validated_row() {
        let original = declare("# author formatting\nkind = solid\nname = canonical-row\nhardness = 90\n").unwrap();
        let canonical = original.canonical_source();
        assert_eq!(declare(&canonical).unwrap(), original);
        assert!(canonical.contains("solid = true"));
        assert!(canonical.contains("heat_capacity = 128"));
    }

    #[test]
    fn program_tables_are_bounded_canonical_data() {
        let d = declare("name = parity\nkind = program\ntable = 0, 1, 1, 0, 1, 0, 0, 1\n").unwrap();
        let program = d.program.expect("a program declaration carries its table");
        assert_eq!(program.canonical(), "0,1,1,0,1,0,0,1");
        let canonical = d.canonical_source();
        assert!(canonical.contains("kind = program\n"));
        assert!(canonical.ends_with("table = 0,1,1,0,1,0,0,1\n"));
        assert_eq!(declare(&canonical).unwrap(), d);
        // Entry order is control/A/B = 000,001,010,011,100,101,110,111.
        assert_eq!(program.evaluate(false, false, false, false), 0);
        assert_eq!(program.evaluate(false, true, false, false), 1);
        assert_eq!(program.evaluate(true, true, false, false), 0);
        assert_eq!(program.evaluate(true, true, true, false), 1);
    }

    #[test]
    fn program_hold_preserves_only_the_output_bit() {
        let d = declare("name = hold\nkind = program\ntable = 2,2,2,2,2,2,2,2\n").unwrap();
        let program = d.program.unwrap();
        assert_eq!(program.evaluate(false, false, false, false), 0);
        assert_eq!(program.evaluate(true, true, true, true), 1);
    }

    #[test]
    fn malformed_program_tables_are_refused() {
        assert_eq!(
            declare("name = missing\nkind = program\n").unwrap_err(),
            DeclareError::Missing("table")
        );
        for table in [
            "0,1,1,0,1,0,0",
            "0,1,1,0,1,0,0,1,0",
            "0,1,1,0,1,0,0,3",
            "0,1,1,0,1,0,0,nope",
            "0,1,1,0,1,0,0,-1",
        ] {
            assert_eq!(
                declare(&format!("name = bad\nkind = program\ntable = {table}\n")).unwrap_err(),
                DeclareError::BadValue("table"),
                "table {table}",
            );
        }
        assert_eq!(
            declare("name = not-a-program\nkind = solid\ntable = 0,0,0,0,0,0,0,0\n").unwrap_err(),
            DeclareError::BadValue("table")
        );
    }

}
