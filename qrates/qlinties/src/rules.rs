//! Advisory rule policy, independently versioned from product and result envelopes.

use serde::{Deserialize, Serialize};

pub const CATALOG_VERSION: u32 = 10;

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

pub const UNUSED_CLASSICAL_PARAMETER: Rule = Rule {
    id: "unused_classical_parameter",
    group: Group::Idiom,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A named Bit, Bits, or Unit parameter has no possible use in its function body.",
    rationale: "An unused parameter can indicate an overlooked input or an intentionally fixed signature.",
    suggestion: "Review whether the parameter should be used. Prefix its name with an underscore if it is intentionally unused.",
};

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

pub const REDUNDANT_REPEAT_ZERO: Rule = Rule {
    id: "redundant_repeat_zero",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A power(op, 0) operation constructor has literal count zero.",
    rationale: "Zero repetitions can be intentional. Ordinary checking still applies to the operation and any input.",
    suggestion: "Check whether zero is intended. Preserve evaluation of any applied input and the required operation checks when revising the expression.",
};

pub const DOUBLE_INVERSE: Rule = Rule {
    id: "double_inverse",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "warning",
    description: "An adjoint(adjoint(op)) constructor nests two adjoints, including when directly applied.",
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

pub const BIT_ANNIHILATOR: Rule = Rule {
    id: "bit_annihilator",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A runtime or basis Bit conjunction combines an expression with literal 0.",
    rationale: "The result is always 0. Evaluating the other operand can perform an explicit quantum operation.",
    suggestion: "Review the fixed result and preserve evaluation of the other operand, including any explicit quantum operation.",
};

pub const BIT_COMPLEMENT: Rule = Rule {
    id: "bit_complement",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A runtime or basis Bit operation combines a local name with its direct negation.",
    rationale: "Conjoining complementary Bits gives 0 and combining them with xor gives 1.",
    suggestion: "Use the literal result if intended, or check whether the two operands should use different names.",
};

pub const BIT_IDENTITY: Rule = Rule {
    id: "bit_identity",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A runtime or basis Bit operation combines an expression with literal 1 using and or literal 0 using xor.",
    rationale: "The remaining operand supplies the same Bit and may perform an explicit operation during its evaluation.",
    suggestion: "Use the other operand with any necessary parentheses and evaluate it once.",
};

pub const BIT_XOR_ONE: Rule = Rule {
    id: "bit_xor_one",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A runtime or basis Bit xor combines an expression with literal 1.",
    rationale: "A negation expresses the same Bit operation directly.",
    suggestion: "Use not on the other operand with any necessary parentheses and evaluate it once.",
};

pub const COHERENT_SAME_ARMS: Rule = Rule {
    id: "coherent_same_arms",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Every arm of a qif or qmatch names the same operation.",
    rationale: "Repeated operation names can indicate a missing distinction between coherent arms.",
    suggestion: "Check whether each arm should use the same operation. Preserve coherent control, input evaluation, and the returned owners when revising it.",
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

pub const EMPTY_STATIC_FOLD: Rule = Rule {
    id: "empty_static_fold",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A for static or qfor static expression has equal literal bounds.",
    rationale: "The half-open range is empty, so the result comes from evaluating the initial carry.",
    suggestion: "Review the range bounds and preserve evaluation of the initial carry, including any explicit quantum operation.",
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

pub const NESTED_BIT_REPETITION: Rule = Rule {
    id: "nested_bit_repetition",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A nested Bit conjunction or xor repeats a bare local operand across both operations.",
    rationale: "A repeated Bit can be written once in a conjunction and cancels in xor.",
    suggestion: "Review the repeated name. If intentional, retain one occurrence in a conjunction or use the remaining Bit in xor.",
};

pub const EQ_OP: Rule = Rule {
    id: "eq_op",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A Bit operation has the same name or literal on both sides.",
    rationale: "Repeated operands can indicate a copy-and-paste error.",
    suggestion: "Check whether the two operands were intended to be different.",
};

pub const IF_KNOWN_BIT_BRANCH: Rule = Rule {
    id: "if_known_bit_branch",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A statement-free branch of a runtime if returns the tested local Bit.",
    rationale: "The condition already establishes the Bit value within the selected branch.",
    suggestion: "Consider writing the established literal Bit in this branch.",
};

pub const IF_NOT_ELSE: Rule = Rule {
    id: "if_not_else",
    group: Group::Idiom,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A runtime conditional starts by negating its Bit condition.",
    rationale: "Putting the positive condition first can make the branch order easier to follow.",
    suggestion: "Use the inner condition and swap the two branch blocks.",
};

pub const IF_REPEATED_CONDITION: Rule = Rule {
    id: "if_repeated_condition",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A runtime if repeats the outer branch's Bit condition by name.",
    rationale: "The enclosing branch already establishes the value of the same local Bit.",
    suggestion: "Use the selected inner block if it is clearer, preserving its statements and bindings.",
};

pub const IF_SAME_THEN_ELSE: Rule = Rule {
    id: "if_same_then_else",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Both branches of a runtime conditional explicitly return the same simple result.",
    rationale: "Identical branch results can indicate a copy-and-paste error.",
    suggestion: "Review both branch results and preserve evaluation of the condition.",
};

pub const LET_AND_RETURN: Rule = Rule {
    id: "let_and_return",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A runtime block returns its final simple binding directly.",
    rationale: "Returning the initializer directly avoids a local name used only for the result.",
    suggestion: "Use the final binding's initializer as the block result.",
};

pub const LITERAL_BIT_EXPRESSION: Rule = Rule {
    id: "literal_bit_expression",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A runtime or basis Bit operation uses only literal operands.",
    rationale: "A single literal expresses the result without evaluating any nonliteral operand.",
    suggestion: "Use the literal result named in the diagnostic if it makes the expression clearer.",
};

pub const LITERAL_IF_CONDITION: Rule = Rule {
    id: "literal_if_condition",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A runtime if uses a literal Bit as its condition.",
    rationale: "A literal selects a fixed branch even though the syntax presents a runtime choice.",
    suggestion: "Review whether the conditional is needed and preserve the selected block's statements and bindings.",
};

pub const LITERAL_MATCH_SCRUTINEE: Rule = Rule {
    id: "literal_match_scrutinee",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An ordinary match selects on an explicit enum variant.",
    rationale: "The written variant selects its matching arm directly.",
    suggestion: "Use the matching arm if it is clearer, preserving its statements and bindings.",
};

pub const LITERAL_STATIC_ARITHMETIC: Rule = Rule {
    id: "literal_static_arithmetic",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A static natural operation combines two literal operands with a representable result.",
    rationale: "A single natural literal can spell out the result without evaluating a helper or binding.",
    suggestion: "Use the computed natural literal if it makes the expression clearer.",
};

pub const LITERAL_STATIC_IF_CONDITION: Rule = Rule {
    id: "literal_static_if_condition",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An if static compares two literal natural numbers.",
    rationale: "The comparison selects a fixed branch independently of generic parameters.",
    suggestion: "Review whether the conditional is needed and preserve the selected block's statements and bindings.",
};

pub const LET_UNDERSCORE_UNTYPED: Rule = Rule {
    id: "let_underscore_untyped",
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A wildcard ignores a classical result of a supported initializer.",
    rationale: "Ignoring a classical value does not consume a quantum owner. Measurement and discard account for the quantum input explicitly.",
    suggestion: "Confirm that the classical result is intentionally unused and preserve any explicit quantum operation.",
};

pub const LET_UNIT_VALUE: Rule = Rule {
    id: "let_unit_value",
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A local name binds the classical Unit returned by a supported call.",
    rationale: "Naming a classical Unit result is separate from any owner consumption that takes place during the call.",
    suggestion: "Review whether the classical Unit result needs a name and preserve evaluation of the call.",
};

pub const MATCH_SAME_ARMS: Rule = Rule {
    id: "match_same_arms",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Every arm of an ordinary match returns the same simple result.",
    rationale: "The selected arm does not change the result. Evaluating the selector can perform an explicit quantum operation.",
    suggestion: "Review the identical arm results and preserve evaluation of the selector, including any explicit quantum operation.",
};

pub const REDUNDANT_LOCALS: Rule = Rule {
    id: "redundant_locals",
    group: Group::Idiom,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An ordinary let binding rebinds an existing runtime local to itself.",
    rationale: "Shadowing a name with the same local value can obscure where the value comes from.",
    suggestion: "Consider referring to the existing local binding directly.",
};

pub const REDUNDANT_STATIC_ARITHMETIC: Rule = Rule {
    id: "redundant_static_arithmetic",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A static natural expression adds or subtracts literal zero or multiplies by literal one.",
    rationale: "The remaining natural operand already expresses the same value.",
    suggestion: "Use the other operand with any necessary parentheses.",
};

pub const REDUNDANT_STATIC_COMPARISON: Rule = Rule {
    id: "redundant_static_comparison",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An if static compares a static natural name with itself.",
    rationale: "Comparing a name with itself selects a fixed branch for every value of the name.",
    suggestion: "Review the operands and preserve the selected branch's statements and bindings if simplifying.",
};

pub const SINGLE_ARM_MATCH: Rule = Rule {
    id: "single_arm_match",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An ordinary match with a nonliteral selector has just one arm.",
    rationale: "Ordinary checking establishes exhaustiveness. Evaluating the selector can perform an explicit quantum operation.",
    suggestion: "Review whether the match is needed and preserve evaluation of the selector and the arm's statements and bindings.",
};

pub const STATIC_MULTIPLY_ZERO: Rule = Rule {
    id: "static_multiply_zero",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A static natural multiplication combines a nonliteral expression with literal zero.",
    rationale: "If the other operand evaluates successfully, multiplication by zero has a fixed result.",
    suggestion: "Review whether zero is intended. Preserve the other operand's checked evaluation if it is required.",
};

pub const STATIC_NAT_ZERO_COMPARISON: Rule = Rule {
    id: "static_nat_zero_comparison",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An if static compares a local natural name with zero and selects a fixed branch.",
    rationale: "A static natural is always greater than or equal to zero.",
    suggestion: "Review the comparison and preserve the selected branch's statements and bindings if simplifying.",
};

pub const STATIC_SELF_SUBTRACTION: Rule = Rule {
    id: "static_self_subtraction",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A static natural subtraction uses the same local natural name on both sides.",
    rationale: "Subtracting a natural from itself gives zero and can indicate an unintended repeated operand.",
    suggestion: "Use literal zero if it is intentional, or check whether one operand should refer to a different natural.",
};

pub const UNCHANGED_STATIC_FOLD_CARRY: Rule = Rule {
    id: "unchanged_static_fold_carry",
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A static fold with a nonempty literal range yields its single carry unchanged and has no statements.",
    rationale: "Each iteration returns the original carry, which may already have required evaluation or a quantum operation.",
    suggestion: "Review whether the fold is needed. Preserve evaluation of the initial carry and any ownership transitions if simplifying.",
};

pub const UNIT_ARG: Rule = Rule {
    id: "unit_arg",
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An argument to a runtime call passes the classical Unit returned by a supported call.",
    rationale: "Evaluating an argument can consume a quantum owner explicitly before the callee receives the classical Unit.",
    suggestion: "Keep this argument and its evaluation order. Review whether the callee needs a classical Unit argument.",
};

// Sorted by diagnostic ID for deterministic enumeration and lookup.
pub const RULES: [Rule; 38] = [
    ABSOLUTE_PATHS,
    BIT_ANNIHILATOR,
    BIT_COMPLEMENT,
    BIT_IDENTITY,
    BIT_XOR_ONE,
    COHERENT_SAME_ARMS,
    DOUBLE_INVERSE,
    DOUBLE_NEGATION,
    EMPTY_STATIC_FOLD,
    EQ_OP,
    IF_KNOWN_BIT_BRANCH,
    IF_NOT_ELSE,
    IF_REPEATED_CONDITION,
    IF_SAME_THEN_ELSE,
    LET_AND_RETURN,
    LET_UNDERSCORE_UNTYPED,
    LET_UNIT_VALUE,
    LITERAL_BIT_EXPRESSION,
    LITERAL_IF_CONDITION,
    LITERAL_MATCH_SCRUTINEE,
    LITERAL_STATIC_ARITHMETIC,
    LITERAL_STATIC_IF_CONDITION,
    MATCH_SAME_ARMS,
    NEEDLESS_BOOL,
    NESTED_BIT_REPETITION,
    REDUNDANT_LOCALS,
    REDUNDANT_REPEAT_ONE,
    REDUNDANT_REPEAT_ZERO,
    REDUNDANT_STATIC_ARITHMETIC,
    REDUNDANT_STATIC_COMPARISON,
    SINGLE_ARM_MATCH,
    STATIC_MULTIPLY_ZERO,
    STATIC_NAT_ZERO_COMPARISON,
    STATIC_SELF_SUBTRACTION,
    UNCHANGED_STATIC_FOLD_CARRY,
    UNIT_ARG,
    UNUSED_CLASSICAL_PARAMETER,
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
        "rules": RULES.as_slice(),
    })
}
