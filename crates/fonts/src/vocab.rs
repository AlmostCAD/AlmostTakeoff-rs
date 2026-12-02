//! Words a mechanical drawing set is made of (vocab.js): what the text gate counts as "this text reads". Upper case.
//! HVAC terms and abbreviations, the words of title blocks, schedules, notes and room names, and common short words.

use regex::Regex;
use std::collections::HashSet;
use std::sync::LazyLock;

const WORDS: &[&str] = &[
    "A", "ABOVE", "ACCESS", "ACT", "ACTIVITY", "ACTUATOR", "ADD", "ADDENDUM", "ADJ", "ADJUST", "ADJUSTABLE", "AFF",
    "AFTER", "AHU", "AIR", "AIRFLOW", "ALL", "ALUM", "ALUMINUM", "AMPS", "AN", "AND", "ANGLE", "APPROVED",
    "ARCHITECT", "ARCHITECTURAL", "ARE", "AREA", "AREAS", "AS", "ASHRAE", "AT", "ATFP", "AUTO", "AUTOMATIC", "AVAILABLE",
    "AXIAL", "BACK", "BACKDRAFT", "BALANCE", "BALANCING", "BAR", "BASE", "BATH", "BATHROOM", "BE", "BELOW", "BETWEEN",
    "BLADE", "BOARD", "BOTTOM", "BOX", "BOXES", "BRANCH", "BREAK", "BREAKROOM", "BUILDING", "BY", "CABINET", "CAP",
    "CEILING", "CENTER", "CFM", "CHASE", "CHECK", "CHIEF", "CIRCULAR", "CLASS", "CLEAR", "CLEARANCE", "CLG", "CLOSET",
    "COIL", "COLD", "COLLAR", "COMBINATION", "COMM", "COMMANDER", "COMMON", "CONC", "CONCEALED", "CONDENSATE", "CONDENSING", "CONFERENCE",
    "CONNECT", "CONNECTION", "CONNECTIONS", "CONSTRUCTION", "CONTINUE", "CONTINUED", "CONTR", "CONTRACTOR", "CONTROL", "CONTROLS", "COOLING", "COORDINATE",
    "COPY", "CORRIDOR", "COVER", "CUH", "CURB", "DAMPER", "DAMPERS", "DATA", "DATE", "DAY", "DB", "DEG",
    "DEMO", "DEMOLISH", "DEMOLITION", "DEPARTMENT", "DEPTH", "DESCRIPTION", "DESIGN", "DETAIL", "DETAILS", "DEVICE", "DEVICES", "DIA",
    "DIAGRAM", "DIFFUSER", "DIFFUSERS", "DIM", "DIMENSION", "DIMENSIONS", "DIRECT", "DIRECTION", "DISCHARGE", "DN", "DO", "DOOR",
    "DOWN", "DRAIN", "DRAWING", "DRAWINGS", "DRIVE", "DROP", "DUCT", "DUCTS", "DUCTWORK", "EACH", "EAST", "EAT",
    "EF", "ELBOW", "ELEC", "ELECTRIC", "ELECTRICAL", "ELEV", "ELEVATION", "ELEVATOR", "EMERGENCY", "END", "ENG", "ENGINEER",
    "ENGINEERING", "ENLARGED", "ENTRY", "EQ", "EQUAL", "EQUIP", "EQUIPMENT", "ESP", "EXHAUST", "EXIST", "EXISTING", "EXPOSED",
    "EXTEND", "EXTERIOR", "FACE", "FACILITIES", "FAN", "FANS", "FD", "FILTER", "FINAL", "FINISH", "FINISHED", "FIRE",
    "FIRST", "FLAT", "FLEX", "FLEXIBLE", "FLOOR", "FLOW", "FLUE", "FOR", "FOURTH", "FPM", "FRAME", "FROM",
    "FSD", "FT", "FULL", "FURNISH", "FUTURE", "GALV", "GALVANIZED", "GAS", "GAUGE", "GENERAL", "GPM", "GRID",
    "GRILLE", "GRILLES", "GROUND", "HALL", "HANGER", "HANGERS", "HEAD", "HEAT", "HEATER", "HEATING", "HEIGHT", "HIGH",
    "HOOD", "HORIZONTAL", "HOT", "HP", "HTG", "HUH", "HVAC", "HYDRONIC", "IN", "INCH", "INFO", "INLET",
    "INSTALL", "INSTALLATION", "INSULATED", "INSULATION", "INTERIOR", "INTO", "IS", "IT", "JANITOR", "KEY", "KEYED", "KITCHEN",
    "LAT", "LAY", "LEAKAGE", "LEAN", "LEGEND", "LENGTH", "LEVEL", "LIFE", "LINE", "LINED", "LINER", "LINEAR",
    "LIST", "LOBBY", "LOCATION", "LOCKER", "LOUVER", "LOW", "LOWER", "MAIN", "MAKEUP", "MANAGER", "MANUAL", "MATCH",
    "MATCHLINE", "MAX", "MAXIMUM", "MBH", "MECH", "MECHANICAL", "MEN", "MIN", "MINIMUM", "MISC", "MODEL", "MOTOR",
    "MOUNT", "MOUNTED", "MULTI", "NAVAL", "NC", "NEAR", "NECK", "NEW", "NO", "NOISE", "NOMINAL", "NORTH",
    "NOT", "NOTE", "NOTED", "NOTES", "NTS", "NUMBER", "OA", "OF", "OFF", "OFFICE", "OFFSET", "ON",
    "ONE", "OPENING", "OPERATED", "OR", "OUT", "OUTDOOR", "OUTLET", "OUTSIDE", "OVAL", "OVER", "PANEL", "PASSAGE",
    "PENTHOUSE", "PER", "PERFORATED", "PHASE", "PIPE", "PIPING", "PLAN", "PLANS", "PLENUM", "PLUMBING", "POINT", "POSITION",
    "PRESSURE", "PROJECT", "PROVIDE", "PUMP", "QTY", "RA", "RADIUS", "RANGE", "RATE", "RECEPTION", "RECTANGULAR", "REF",
    "REFER", "REFRIGERANT", "REGISTER", "REHEAT", "RELIEF", "REMOVE", "REMOVED", "REPLACE", "REQUIRED", "RESTROOM", "RETURN", "REV",
    "REVISION", "RISER", "ROOF", "ROOM", "ROOMS", "ROUND", "ROUTE", "RPM", "RTU", "SA", "SCALE", "SCHEDULE",
    "SCHEDULES", "SEAL", "SECOND", "SECTION", "SECTIONS", "SEE", "SENSOR", "SEQUENCE", "SERVED", "SERVES", "SERVICE", "SHAFT",
    "SHALL", "SHEET", "SHOP", "SHOWER", "SIDE", "SIZE", "SIZES", "SLOT", "SLOTS", "SMOKE", "SOUTH", "SPACE",
    "SPEED", "SPLIT", "SQ", "SQUARE", "STAIR", "STANDARD", "STATIC", "STORAGE", "SUPPLY", "SUPPORT", "SYMBOL", "SYMBOLS",
    "SYSTEM", "SYSTEMS", "TA", "TAG", "TAP", "TEE", "TEMP", "TEMPERATURE", "TERMINAL", "THE", "THERMOSTAT", "THIRD",
    "THIS", "THROW", "THRU", "TO", "TOILET", "TON", "TONS", "TOP", "TOTAL", "TRANSFER", "TRANSITION", "TURN",
    "TURNING", "TYP", "TYPE", "TYPICAL", "UH", "UNDER", "UNIT", "UNITS", "UNLESS", "UNO", "UP", "UPPER",
    "USE", "VALVE", "VANES", "VAV", "VELOCITY", "VENT", "VENTILATION", "VERIFY", "VERTICAL", "VESTIBULE", "VOLUME", "VOLTS",
    "WALL", "WALLS", "WASHINGTON", "WATER", "WEST", "WG", "WIDTH", "WITH", "WOMEN", "WORK", "WORKROOM", "YES",
    "ZONE",
];

/// The vocabulary.
pub static VOCAB: LazyLock<HashSet<&'static str>> = LazyLock::new(|| WORDS.iter().copied().collect());

/// Size and tag shapes a drawing writes: 12"x10", 8"Ø, 36"/28", VAV-3B-11, A150, B212, M-501, 1/8", 10'-6".
static SHAPES: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r#"^\d+(?:\.\d+)?"?[xX×]\d+(?:\.\d+)?"?$"#,
        r#"^\d+(?:\.\d+)?"?[Øø]$"#,
        r#"^\d+(?:\.\d+)?"?/\d+(?:\.\d+)?"?$"#,
        r#"^[A-Z]{1,5}-\d{0,2}[A-Z]{0,2}-?\d{1,3}[A-Z]?$"#,
        r#"^[A-Z]{1,2}\d{2,4}(?:\.\d+)?[A-Z]?$"#,
        r#"^[A-Z]\d{2,4}$"#,
        r#"^\d+'-\d+(?:\s?\d+/\d+)?"?$"#,
        r#"^\d+(?:[.,]\d+)*$"#,
        r#"^\(?[A-Z0-9]{1,3}\)?$"#,
    ]
    .iter()
    .map(|s| Regex::new(s).unwrap())
    .collect()
});

/// The token with its leading and trailing punctuation off (/^[([{"'.,;:]+|[)\]}"'.,;:]+$/g).
pub fn strip_punct(t: &str) -> &str {
    let t = t.trim_start_matches(|c: char| "([{\"'.,;:".contains(c));
    t.trim_end_matches(|c: char| ")]}\"'.,;:".contains(c))
}

/// Does a token read like a drawing's text?
pub fn token_reads(tok: &str) -> bool {
    let up = tok.to_uppercase();
    let t = strip_punct(&up);
    if t.is_empty() {
        return false;
    }
    if VOCAB.contains(t) {
        return true;
    }
    if t.len() >= 4 && t.bytes().all(|b| b.is_ascii_uppercase()) {
        if let Some(base) = t.strip_suffix('S') {
            if VOCAB.contains(base) {
                return true;
            }
        }
    }
    SHAPES.iter().any(|re| re.is_match(t))
}

/// Splits a text on /[\s,;]+/.
pub fn tokens(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() || c == ',' || c == ';').filter(|t| !t.is_empty())
}

/// The text gate: the share of the tokens of a text that read (0..1), and how many tokens there were.
pub fn text_score(text: &str) -> (f64, usize) {
    let toks: Vec<&str> = tokens(text).filter(|t| t.encode_utf16().count() >= 2).collect();
    if toks.is_empty() {
        return (0.0, 0);
    }
    let good = toks.iter().filter(|t| token_reads(t)).count();
    (good as f64 / toks.len() as f64, toks.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawing_words_and_shapes_read() {
        assert!(token_reads("DUCT"));
        assert!(token_reads("diffusers"));
        assert!(token_reads("12\"x10\""));
        assert!(token_reads("VAV-3B-11"));
        assert!(token_reads("(A)"));
        assert!(!token_reads("QZXWV"));
        let (s, n) = text_score("SUPPLY AIR DUCT QZXW");
        assert_eq!(n, 4);
        assert!((s - 0.75).abs() < 1e-9);
    }
}
