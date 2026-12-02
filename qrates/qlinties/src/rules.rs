//! Advisory rule policy, independently versioned from product and result envelopes.

use serde::{Deserialize, Serialize};

pub const CATALOG_VERSION: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Idiom,
    Complexity,
    Resource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Promotion {
    Advisory,
    CheckerCandidate,
    TheoremCandidate,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Rule {
    pub id: &'static str,
    pub group: Group,
    pub promotion: Promotion,
    pub default_severity: &'static str,
    pub description: &'static str,
    pub rationale: &'static str,
    #[serde(skip_serializing)]
    pub suggestion: &'static str,
}

pub const UNUSED_IMPORT: Rule = Rule {
    id: "unused_import",
    group: Group::Idiom,
    promotion: Promotion::Advisory,
    default_severity: "warning",
    description: "An import has no possible use in the local module.",
    rationale: "Import hygiene is a style preference; unused imports remain valid Qleisli.",
    suggestion: "Remove the unused import.",
};

pub const REDUNDANT_REPEAT_ONE: Rule = Rule {
    id: "redundant_repeat_one",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "warning",
    description: "A power(op, 1) operation constructor has literal count one.",
    rationale: "Choosing a simpler spelling is advisory; a one-repetition constructor remains valid.",
    suggestion: "Use the operation directly instead of the one-repetition constructor.",
};

pub const DOUBLE_INVERSE: Rule = Rule {
    id: "double_inverse",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "warning",
    description: "A static adjoint(adjoint(op)) constructor nests two adjoints.",
    rationale: "Choosing a simpler spelling is advisory; nested inverses remain valid.",
    suggestion: "Use the original operation instead of the two inverse constructors.",
};

pub const ABSOLUTE_PATHS: Rule = Rule {
    id: "absolute_paths",
    group: Group::Idiom,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A call uses a module-qualified path for an unshadowed, explicitly imported declaration.",
    rationale: "An available short import can make a local call easier to read.",
    suggestion: "Consider using the imported name at this call.",
};

pub const DOUBLE_NEGATION: Rule = Rule {
    id: "double_negation",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A Bit expression applies not twice.",
    rationale: "One Bit expression is easier to read without two explicit negations.",
    suggestion: "Consider using the inner Bit expression directly.",
};

pub const NEEDLESS_BOOL: Rule = Rule {
    id: "needless_bool",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A runtime conditional has statement-free branches with opposite literal Bit results.",
    rationale: "The conditional can be expressed using its Bit condition and, if needed, one negation.",
    suggestion: "Use the condition when the first branch yields 1, or negate it when the first branch yields 0.",
};

// Sorted by diagnostic ID for deterministic enumeration and lookup.
pub const RULES: [Rule; 6] = [
    ABSOLUTE_PATHS,
    DOUBLE_INVERSE,
    DOUBLE_NEGATION,
    NEEDLESS_BOOL,
    REDUNDANT_REPEAT_ONE,
    UNUSED_IMPORT,
];

pub fn find(id: &str) -> Option<&'static Rule> {
    RULES.iter().find(|rule| rule.id == id)
}

pub fn catalog() -> serde_json::Value {
    serde_json::json!({
        "catalog_version": CATALOG_VERSION,
        "groups": [
            {"id": Group::Idiom, "description": "Local conventions, import hygiene, and standard-library idioms."},
            {"id": Group::Complexity, "description": "Unnecessarily complex syntax with a simpler spelling."},
            {"id": Group::Resource, "description": "Advisory resource-use observations; no resource-safety guarantee."},
        ],
        "promotion_policies": [
            {"id": Promotion::Advisory, "description": "Remains advisory; no planned promotion to an acceptance condition or theorem obligation."},
            {"id": Promotion::CheckerCandidate, "description": "May be retired when ordinary Qleisli checking enforces the condition."},
            {"id": Promotion::TheoremCandidate, "description": "May be retired when a Qleisli theorem obligation covers the condition."},
        ],
        "rules": RULES,
    })
}
