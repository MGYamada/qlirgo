//! Advisory rule policy, independently versioned from product and result envelopes.

use serde::{Deserialize, Serialize};

pub const CATALOG_VERSION: u32 = 14;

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
    #[serde(skip_serializing)]
    pub example: &'static str,
    #[serde(skip_serializing)]
    pub corrected_example: Option<&'static str>,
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
    example: "fn sample(unused: Bit) -> Bit { 1 }",
    corrected_example: Some("fn sample(_unused: Bit) -> Bit { 1 }"),
    group: Group::Idiom,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A named Bit, Bits, or Unit parameter has no possible use in its function body.",
    rationale: "An unused parameter can indicate an overlooked input or an intentionally fixed signature.",
    suggestion: "Review whether the parameter should be used. Prefix its name with an underscore if it is intentionally unused.",
};

pub const UNUSED_IMPORT: Rule = Rule {
    id: "unused_import",
    example: "use std::gate::x;\nfn sample(b: Bit) -> Bit { b }",
    corrected_example: Some("fn sample(b: Bit) -> Bit { b }"),
    group: Group::Idiom,
    promotion: Promotion::Advisory,
    default_severity: "warning",
    description: "An import has no possible use in the local module.",
    rationale: "Import hygiene is a style preference; unused imports remain valid Qleisli.",
    suggestion: "Remove the unused import.",
};

pub const REDUNDANT_REPEAT_ONE: Rule = Rule {
    id: "redundant_repeat_one",
    example: "unitary fn sample(q: Q<Bit>) -> Q<Bit> { power(x, 1)(q) }",
    corrected_example: Some("unitary fn sample(q: Q<Bit>) -> Q<Bit> { x(q) }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "warning",
    description: "A power(op, 1) operation constructor has literal count one.",
    rationale: "Choosing a simpler spelling is advisory; a one-repetition constructor remains valid.",
    suggestion: "Use the operation directly instead of the one-repetition constructor.",
};

pub const REDUNDANT_REPEAT_ZERO: Rule = Rule {
    id: "redundant_repeat_zero",
    example: "unitary fn sample(q: Q<Bit>) -> Q<Bit> { power(x, 0)(q) }",
    corrected_example: Some("unitary fn sample(q: Q<Bit>) -> Q<Bit> { q }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A power(op, 0) operation constructor has literal count zero.",
    rationale: "Zero repetitions can be intentional. Ordinary checking still applies to the operation and any input.",
    suggestion: "Check whether zero is intended. Preserve evaluation of any applied input and the required operation checks when revising the expression.",
};

pub const DOUBLE_INVERSE: Rule = Rule {
    id: "double_inverse",
    example: "use std::gate::s;\nunitary fn sample(q: Q<Bit>) -> Q<Bit> { adjoint(adjoint(s))(q) }",
    corrected_example: Some("use std::gate::s;\nunitary fn sample(q: Q<Bit>) -> Q<Bit> { s(q) }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "warning",
    description: "An adjoint(adjoint(op)) constructor nests two adjoints, including when directly applied.",
    rationale: "Choosing a simpler spelling is advisory; nested inverses remain valid.",
    suggestion: "Use the original operation instead of the two inverse constructors.",
};

pub const ABSOLUTE_PATHS: Rule = Rule {
    id: "absolute_paths",
    example: "use std::gate::x;\nunitary fn sample(q: Q<Bit>) -> Q<Bit> { std::gate::x(q) }",
    corrected_example: Some("use std::gate::x;\nunitary fn sample(q: Q<Bit>) -> Q<Bit> { x(q) }"),
    group: Group::Idiom,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A call uses a module-qualified path for an unshadowed, explicitly imported declaration.",
    rationale: "An available short import can make a local call easier to read.",
    suggestion: "Consider using the imported name at this call.",
};

pub const BIT_ANNIHILATOR: Rule = Rule {
    id: "bit_annihilator",
    example: "fn sample(b: Bit) -> Bit { b and 0 }",
    corrected_example: Some("fn sample(b: Bit) -> Bit { 0 }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A runtime or basis Bit conjunction combines an expression with literal 0.",
    rationale: "The result is always 0. Evaluating the other operand can perform an explicit quantum operation.",
    suggestion: "Review the fixed result and preserve evaluation of the other operand, including any explicit quantum operation.",
};

pub const BIT_COMPLEMENT: Rule = Rule {
    id: "bit_complement",
    example: "fn sample(b: Bit) -> Bit { b and not b }",
    corrected_example: Some("fn sample(b: Bit) -> Bit { 0 }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A runtime or basis Bit operation combines a local name with its direct negation.",
    rationale: "Conjoining complementary Bits gives 0 and combining them with xor gives 1.",
    suggestion: "Use the literal result if intended, or check whether the two operands should use different names.",
};

pub const BIT_IDENTITY: Rule = Rule {
    id: "bit_identity",
    example: "fn sample(b: Bit) -> Bit { b and 1 }",
    corrected_example: Some("fn sample(b: Bit) -> Bit { b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A runtime or basis Bit operation combines an expression with literal 1 using and or literal 0 using xor.",
    rationale: "The remaining operand supplies the same Bit and may perform an explicit operation during its evaluation.",
    suggestion: "Use the other operand with any necessary parentheses and evaluate it once.",
};

pub const BIT_XOR_ONE: Rule = Rule {
    id: "bit_xor_one",
    example: "fn sample(b: Bit) -> Bit { b xor 1 }",
    corrected_example: Some("fn sample(b: Bit) -> Bit { not b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A runtime or basis Bit xor combines an expression with literal 1.",
    rationale: "A negation expresses the same Bit operation directly.",
    suggestion: "Use not on the other operand with any necessary parentheses and evaluate it once.",
};

pub const COHERENT_SAME_ARMS: Rule = Rule {
    id: "coherent_same_arms",
    example: "unitary fn sample(c: Q<Bit>, q: Q<Bit>) -> (Q<Bit>, Q<Bit>) {\n    qif(c, q) { 0 => x, 1 => x }\n}",
    corrected_example: None,
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Every arm of a qif or qmatch names the same operation.",
    rationale: "Repeated operation names can indicate a missing distinction between coherent arms.",
    suggestion: "Check whether each arm should use the same operation. Preserve coherent control, input evaluation, and the returned owners when revising it.",
};

pub const DOUBLE_NEGATION: Rule = Rule {
    id: "double_negation",
    example: "fn sample(b: Bit) -> Bit { not not b }",
    corrected_example: Some("fn sample(b: Bit) -> Bit { b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A Bit expression applies not twice.",
    rationale: "One Bit expression is easier to read without two explicit negations.",
    suggestion: "Consider using the inner Bit expression directly.",
};

pub const EMPTY_STATIC_FOLD: Rule = Rule {
    id: "empty_static_fold",
    example: "fn sample(b: Bit) -> Bit { for static i in 3..3 carry v = b { yield not v; } }",
    corrected_example: Some("fn sample(b: Bit) -> Bit { b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A for static or qfor static expression has equal literal bounds.",
    rationale: "The half-open range is empty, so the result comes from evaluating the initial carry.",
    suggestion: "Review the range bounds and preserve evaluation of the initial carry, including any explicit quantum operation.",
};

pub const NEEDLESS_BOOL: Rule = Rule {
    id: "needless_bool",
    example: "fn sample(b: Bit) -> Bit { if b { 1 } else { 0 } }",
    corrected_example: Some("fn sample(b: Bit) -> Bit { b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A runtime conditional has statement-free branches with opposite literal Bit results.",
    rationale: "The conditional can be expressed using its Bit condition and, if needed, one negation.",
    suggestion: "Use the condition when the first branch yields 1, or negate it when the first branch yields 0.",
};

pub const NESTED_BIT_REPETITION: Rule = Rule {
    id: "nested_bit_repetition",
    example: "fn sample(a: Bit, b: Bit) -> Bit { a xor (b xor a) }",
    corrected_example: Some("fn sample(a: Bit, b: Bit) -> Bit { b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A nested Bit conjunction or xor repeats a bare local operand across both operations.",
    rationale: "A repeated Bit can be written once in a conjunction and cancels in xor.",
    suggestion: "Review the repeated name. If intentional, retain one occurrence in a conjunction or use the remaining Bit in xor.",
};

pub const EQ_OP: Rule = Rule {
    id: "eq_op",
    example: "fn sample(b: Bit) -> Bit { b xor b }",
    corrected_example: Some("fn sample(b: Bit) -> Bit { 0 }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A Bit operation has the same name or literal on both sides.",
    rationale: "Repeated operands can indicate a copy-and-paste error.",
    suggestion: "Check whether the two operands were intended to be different.",
};

pub const IF_KNOWN_BIT_BRANCH: Rule = Rule {
    id: "if_known_bit_branch",
    example: "fn sample(a: Bit, b: Bit) -> Bit { if a { a } else { b } }",
    corrected_example: Some("fn sample(a: Bit, b: Bit) -> Bit { if a { 1 } else { b } }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A statement-free branch of a runtime if returns the tested local Bit.",
    rationale: "The condition already establishes the Bit value within the selected branch.",
    suggestion: "Consider writing the established literal Bit in this branch.",
};

pub const IF_NOT_ELSE: Rule = Rule {
    id: "if_not_else",
    example: "fn sample(flag: Bit, a: Bit, b: Bit) -> Bit { if not flag { a } else { b } }",
    corrected_example: Some(
        "fn sample(flag: Bit, a: Bit, b: Bit) -> Bit { if flag { b } else { a } }",
    ),
    group: Group::Idiom,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A runtime conditional starts by negating its Bit condition.",
    rationale: "Putting the positive condition first can make the branch order easier to follow.",
    suggestion: "Use the inner condition and swap the two branch blocks.",
};

pub const IF_REPEATED_CONDITION: Rule = Rule {
    id: "if_repeated_condition",
    example: "fn sample(flag: Bit, b: Bit) -> Bit { if flag { if flag { b } else { 1 } } else { 0 } }",
    corrected_example: Some("fn sample(flag: Bit, b: Bit) -> Bit { if flag { b } else { 0 } }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A runtime if repeats the outer branch's Bit condition by name.",
    rationale: "The enclosing branch already establishes the value of the same local Bit.",
    suggestion: "Use the selected inner block if it is clearer, preserving its statements and bindings.",
};

pub const IF_SAME_THEN_ELSE: Rule = Rule {
    id: "if_same_then_else",
    example: "fn sample(a: Bit, b: Bit) -> Bit { if a { b } else { b } }",
    corrected_example: Some("fn sample(a: Bit, b: Bit) -> Bit { b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Both branches of a runtime conditional explicitly return the same simple result.",
    rationale: "Identical branch results can indicate a copy-and-paste error.",
    suggestion: "Review both branch results and preserve evaluation of the condition.",
};

pub const LET_AND_RETURN: Rule = Rule {
    id: "let_and_return",
    example: "fn sample(b: Bit) -> Bit { let value = not b; value }",
    corrected_example: Some("fn sample(b: Bit) -> Bit { not b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A runtime block returns its final simple binding directly.",
    rationale: "Returning the initializer directly avoids a local name used only for the result.",
    suggestion: "Use the final binding's initializer as the block result.",
};

pub const LITERAL_BIT_EXPRESSION: Rule = Rule {
    id: "literal_bit_expression",
    example: "fn sample() -> Bit { 1 and 0 }",
    corrected_example: Some("fn sample() -> Bit { 0 }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A runtime or basis Bit operation uses only literal operands.",
    rationale: "A single literal expresses the result without evaluating any nonliteral operand.",
    suggestion: "Use the literal result named in the diagnostic if it makes the expression clearer.",
};

pub const LITERAL_IF_CONDITION: Rule = Rule {
    id: "literal_if_condition",
    example: "fn sample(b: Bit) -> Bit { if 1 { not b } else { b } }",
    corrected_example: Some("fn sample(b: Bit) -> Bit { not b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A runtime if uses a literal Bit as its condition.",
    rationale: "A literal selects a fixed branch even though the syntax presents a runtime choice.",
    suggestion: "Review whether the conditional is needed and preserve the selected block's statements and bindings.",
};

pub const LITERAL_MATCH_SCRUTINEE: Rule = Rule {
    id: "literal_match_scrutinee",
    example: "enum Choice { First, Second }\nfn sample() -> Bit { match Choice::Second { Choice::First => 0, Choice::Second => 1 } }",
    corrected_example: Some("fn sample() -> Bit { 1 }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An ordinary match selects on an explicit enum variant.",
    rationale: "The written variant selects its matching arm directly.",
    suggestion: "Use the matching arm if it is clearer, preserving its statements and bindings.",
};

pub const LITERAL_STATIC_ARITHMETIC: Rule = Rule {
    id: "literal_static_arithmetic",
    example: "static fn sample() -> Nat { 2 + 3 }",
    corrected_example: Some("static fn sample() -> Nat { 5 }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A static natural operation combines two literal operands with a representable result.",
    rationale: "A single natural literal can spell out the result without evaluating a helper or binding.",
    suggestion: "Use the computed natural literal if it makes the expression clearer.",
};

pub const LITERAL_STATIC_IF_CONDITION: Rule = Rule {
    id: "literal_static_if_condition",
    example: "fn sample(b: Bit) -> Bit { if static 1 < 2 { b } else { not b } }",
    corrected_example: Some("fn sample(b: Bit) -> Bit { b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An if static compares two literal natural numbers.",
    rationale: "The comparison selects a fixed branch independently of generic parameters.",
    suggestion: "Review whether the conditional is needed and preserve the selected block's statements and bindings.",
};

pub const LET_UNDERSCORE_UNTYPED: Rule = Rule {
    id: "let_underscore_untyped",
    example: "fn sample() -> Bit { let _ = 0; 1 }",
    corrected_example: Some("fn sample() -> Bit { 1 }"),
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A wildcard ignores a classical result of a supported initializer.",
    rationale: "Ignoring a classical value does not consume a quantum owner. Measurement and discard account for the quantum input explicitly.",
    suggestion: "Confirm that the classical result is intentionally unused and preserve any explicit quantum operation.",
};

pub const LET_UNIT_VALUE: Rule = Rule {
    id: "let_unit_value",
    example: "classical fn receipt() -> Unit { () }\nfn sample() -> Unit { let marker = receipt(); marker }",
    corrected_example: Some(
        "classical fn receipt() -> Unit { () }\nfn sample() -> Unit { receipt() }",
    ),
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A local name binds the classical Unit returned by a supported call.",
    rationale: "Naming a classical Unit result is separate from any owner consumption that takes place during the call.",
    suggestion: "Review whether the classical Unit result needs a name and preserve evaluation of the call.",
};

pub const MATCH_SAME_ARMS: Rule = Rule {
    id: "match_same_arms",
    example: "enum Choice { First, Second }\nfn sample(c: Choice) -> Bit { match c { Choice::First => 1, Choice::Second => 1 } }",
    corrected_example: Some("enum Choice { First, Second }\nfn sample(c: Choice) -> Bit { 1 }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Every arm of an ordinary match returns the same simple result.",
    rationale: "The selected arm does not change the result. Evaluating the selector can perform an explicit quantum operation.",
    suggestion: "Review the identical arm results and preserve evaluation of the selector, including any explicit quantum operation.",
};

pub const REDUNDANT_LOCALS: Rule = Rule {
    id: "redundant_locals",
    example: "fn sample(b: Bit) -> Bit { let b = b; not b }",
    corrected_example: Some("fn sample(b: Bit) -> Bit { not b }"),
    group: Group::Idiom,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An ordinary let binding rebinds an existing runtime local to itself.",
    rationale: "Shadowing a name with the same local value can obscure where the value comes from.",
    suggestion: "Consider referring to the existing local binding directly.",
};

pub const REDUNDANT_STATIC_ARITHMETIC: Rule = Rule {
    id: "redundant_static_arithmetic",
    example: "static fn sample[const n: Nat]() -> Nat { n + 0 }",
    corrected_example: Some("static fn sample[const n: Nat]() -> Nat { n }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A static natural expression adds or subtracts literal zero or multiplies by literal one.",
    rationale: "The remaining natural operand already expresses the same value.",
    suggestion: "Use the other operand with any necessary parentheses.",
};

pub const REDUNDANT_STATIC_COMPARISON: Rule = Rule {
    id: "redundant_static_comparison",
    example: "fn sample[const n: Nat](b: Bit) -> Bit { if static n <= n { b } else { not b } }",
    corrected_example: Some("fn sample[const n: Nat](b: Bit) -> Bit { b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An if static compares a static natural name with itself.",
    rationale: "Comparing a name with itself selects a fixed branch for every value of the name.",
    suggestion: "Review the operands and preserve the selected branch's statements and bindings if simplifying.",
};

pub const SINGLE_ARM_MATCH: Rule = Rule {
    id: "single_arm_match",
    example: "enum Only { Item }\nfn sample(c: Only, b: Bit) -> Bit { match c { Only::Item => b } }",
    corrected_example: Some("enum Only { Item }\nfn sample(c: Only, b: Bit) -> Bit { b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An ordinary match with a nonliteral selector has just one arm.",
    rationale: "Ordinary checking establishes exhaustiveness. Evaluating the selector can perform an explicit quantum operation.",
    suggestion: "Review whether the match is needed and preserve evaluation of the selector and the arm's statements and bindings.",
};

pub const STATIC_MULTIPLY_ZERO: Rule = Rule {
    id: "static_multiply_zero",
    example: "static fn sample[const n: Nat]() -> Nat { n * 0 }",
    corrected_example: Some("static fn sample[const n: Nat]() -> Nat { 0 }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A static natural multiplication combines a nonliteral expression with literal zero.",
    rationale: "If the other operand evaluates successfully, multiplication by zero has a fixed result.",
    suggestion: "Review whether zero is intended. Preserve the other operand's checked evaluation if it is required.",
};

pub const STATIC_NAT_ZERO_COMPARISON: Rule = Rule {
    id: "static_nat_zero_comparison",
    example: "fn sample[const n: Nat](b: Bit) -> Bit { if static n >= 0 { b } else { not b } }",
    corrected_example: Some("fn sample[const n: Nat](b: Bit) -> Bit { b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An if static compares a local natural name with zero and selects a fixed branch.",
    rationale: "A static natural is always greater than or equal to zero.",
    suggestion: "Review the comparison and preserve the selected branch's statements and bindings if simplifying.",
};

pub const STATIC_SELF_SUBTRACTION: Rule = Rule {
    id: "static_self_subtraction",
    example: "static fn sample[const n: Nat]() -> Nat { n - n }",
    corrected_example: Some("static fn sample[const n: Nat]() -> Nat { 0 }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A static natural subtraction uses the same local natural name on both sides.",
    rationale: "Subtracting a natural from itself gives zero and can indicate an unintended repeated operand.",
    suggestion: "Use literal zero if it is intentional, or check whether one operand should refer to a different natural.",
};

pub const UNCHANGED_STATIC_FOLD_CARRY: Rule = Rule {
    id: "unchanged_static_fold_carry",
    example: "fn sample(b: Bit) -> Bit { for static i in 1..3 carry v = b { yield v; } }",
    corrected_example: Some("fn sample(b: Bit) -> Bit { b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A static fold with a nonempty literal range yields its single carry unchanged and has no statements.",
    rationale: "Each iteration returns the original carry, which may already have required evaluation or a quantum operation.",
    suggestion: "Review whether the fold is needed. Preserve evaluation of the initial carry and any ownership transitions if simplifying.",
};

pub const UNIT_ARG: Rule = Rule {
    id: "unit_arg",
    example: "classical fn receipt() -> Unit { () }\nfn sink(_: Unit) -> Bit { 1 }\nfn sample() -> Bit { sink(receipt()) }",
    corrected_example: None,
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An argument to a runtime call passes the classical Unit returned by a supported call.",
    rationale: "Evaluating an argument can consume a quantum owner explicitly before the callee receives the classical Unit.",
    suggestion: "Keep this argument and its evaluation order. Review whether the callee needs a classical Unit argument.",
};

pub const BIT_FACTOR_COMMON_OPERAND: Rule = Rule {
    id: "bit_factor_common_operand",
    example: "fn sample(a: Bit, b: Bit, c: Bit) -> Bit { (a and b) xor (a and c) }",
    corrected_example: Some("fn sample(a: Bit, b: Bit, c: Bit) -> Bit { a and (b xor c) }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An xor combines two conjunctions that share one of three distinct local Bit operands.",
    rationale: "Factoring the shared Bit makes the common condition explicit and saves one conjunction.",
    suggestion: "Factor the common Bit into one conjunction with the xor of the other two Bits.",
};

pub const BIT_MIXED_ABSORPTION: Rule = Rule {
    id: "bit_mixed_absorption",
    example: "fn sample(a: Bit, b: Bit) -> Bit { a and (b xor a) }",
    corrected_example: Some("fn sample(a: Bit, b: Bit) -> Bit { a and not b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A local Bit occurs in both an xor and a conjunction with the same second local Bit.",
    rationale: "These two-level forms return the repeated Bit only when the other Bit is zero.",
    suggestion: "Consider a conjunction of the repeated Bit and the negation of the other Bit.",
};

pub const BIT_NESTED_COMPLEMENT: Rule = Rule {
    id: "bit_nested_complement",
    example: "fn sample(a: Bit, b: Bit) -> Bit { a and (b and not a) }",
    corrected_example: Some("fn sample(a: Bit, b: Bit) -> Bit { 0 }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A conjunction combines a local Bit with a nested conjunction containing its negation and a different local Bit.",
    rationale: "A Bit and its complement cannot both be one.",
    suggestion: "Consider literal 0 for this conjunction of local Bits.",
};

pub const BIT_XOR_NEGATED_OPERANDS: Rule = Rule {
    id: "bit_xor_negated_operands",
    example: "fn sample(a: Bit, b: Bit) -> Bit { (not a) xor (not b) }",
    corrected_example: Some("fn sample(a: Bit, b: Bit) -> Bit { a xor b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Both operands of a Bit xor are directly negated.",
    rationale: "Complementing both inputs preserves xor parity.",
    suggestion: "Remove the two negations while evaluating each original input once in its original order.",
};

pub const IF_BIT_XOR: Rule = Rule {
    id: "if_bit_xor",
    example: "fn sample(flag: Bit, other: Bit) -> Bit { if flag { not other } else { other } }",
    corrected_example: Some("fn sample(flag: Bit, other: Bit) -> Bit { flag xor other }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A conditional on a local Bit chooses between a different local Bit and its negation.",
    rationale: "The condition acts as a Bit toggle and both branches read the same local value.",
    suggestion: "Consider xor or its negation to express the toggle.",
};

pub const IF_FIXED_BIT_RESULT: Rule = Rule {
    id: "if_fixed_bit_result",
    example: "fn sample(flag: Bit) -> Bit { if flag { flag } else { not flag } }",
    corrected_example: Some("fn sample(flag: Bit) -> Bit { 1 }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A conditional on a local Bit returns a fixed Bit by reading or negating that condition in a branch.",
    rationale: "Each branch already fixes its condition, which can make both branch results equal.",
    suggestion: "Consider using the indicated literal Bit.",
};

pub const IMMEDIATE_RECORD_PROJECTION: Rule = Rule {
    id: "immediate_record_projection",
    example: "struct Pair { first: Bit, second: Bit }\nfn sample(a: Bit, b: Bit) -> Bit { Pair { first: a, second: b }.first }",
    corrected_example: Some("fn sample(a: Bit, b: Bit) -> Bit { a }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A field is read directly from a newly constructed record with simple field values.",
    rationale: "The temporary record can obscure which field is used.",
    suggestion: "Consider using the selected value directly when all field evaluation and ownership transfers are preserved.",
};

pub const NESTED_LITERAL_STATIC_ARITHMETIC: Rule = Rule {
    id: "nested_literal_static_arithmetic",
    example: "static fn sample() -> Nat { ((1 + 2) + 3) + 4 }",
    corrected_example: Some("static fn sample() -> Nat { 10 }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Nested literal static arithmetic has a fully defined unsigned 32-bit result.",
    rationale: "The complete calculation can be expressed as one literal when every intermediate operation is valid.",
    suggestion: "Consider using the reported natural literal.",
};

pub const SINGLE_ITERATION_STATIC_FOLD: Rule = Rule {
    id: "single_iteration_static_fold",
    example: "fn sample(b: Bit) -> Bit { for static _i in 2..3 carry v = b { yield not v; } }",
    corrected_example: Some("fn sample(b: Bit) -> Bit { not b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "The literal bounds of a static fold differ by exactly one iteration.",
    rationale: "A fold with one known iteration can obscure a single carry transition.",
    suggestion: "Consider spelling the single iteration directly while preserving the index, initial carry, and ownership transitions.",
};

pub const STATIC_AFFINE_COMPARISON: Rule = Rule {
    id: "static_affine_comparison",
    example: "fn sample[const n: Nat](b: Bit) -> Bit { if static n + 1 < 2 + n { b } else { not b } }",
    corrected_example: None,
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A static conditional compares two additions with the same local natural and different or equal literal offsets.",
    rationale: "On defined additions, the offsets determine the order of the two results.",
    suggestion: "Review the selected branch and preserve the checked additions and any overflow conditions.",
};

pub const STATIC_IF_SAME_RESULT: Rule = Rule {
    id: "static_if_same_result",
    example: "fn sample[const n: Nat](b: Bit) -> Bit { if static n == 0 { b } else { b } }",
    corrected_example: Some("fn sample[const n: Nat](b: Bit) -> Bit { b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Both branches of a static conditional return the same simple result.",
    rationale: "The branch choice does not distinguish the returned value.",
    suggestion: "Consider sharing the result while preserving predicate evaluation and its static checks.",
};

pub const STATIC_NAT_UPPER_BOUND_COMPARISON: Rule = Rule {
    id: "static_nat_upper_bound_comparison",
    example: "fn sample[const n: Nat](b: Bit) -> Bit { if static n <= 4294967295 { b } else { not b } }",
    corrected_example: Some("fn sample[const n: Nat](b: Bit) -> Bit { b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A static conditional compares a local natural against 4294967295 with an operator that fixes the branch.",
    rationale: "An unsigned 32-bit natural cannot exceed 4294967295.",
    suggestion: "Review the branch that is always selected for this comparison.",
};

pub const STATIC_REPEATED_ADDEND: Rule = Rule {
    id: "static_repeated_addend",
    example: "static fn sample[const n: Nat]() -> Nat { n + n }",
    corrected_example: Some("static fn sample[const n: Nat]() -> Nat { 2 * n }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A static natural is added to itself using the same visible name twice.",
    rationale: "Multiplication by two has the same result and the same checked overflow boundary.",
    suggestion: "Consider multiplying the natural by 2.",
};

pub const UNUSED_STATIC_FOLD_INDEX: Rule = Rule {
    id: "unused_static_fold_index",
    example: "fn sample(b: Bit) -> Bit { for static i in 0..2 carry v = b { yield not v; } }",
    corrected_example: Some(
        "fn sample(b: Bit) -> Bit { for static _i in 0..2 carry v = b { yield not v; } }",
    ),
    group: Group::Idiom,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A static fold index has no possible use in its body.",
    rationale: "An explicitly unused index makes it clear that the body depends on the carry and other inputs.",
    suggestion: "If the index is intentionally unused, give it a name beginning with an underscore.",
};

pub const UNUSED_STATIC_LOCAL: Rule = Rule {
    id: "unused_static_local",
    example: "fn sample(b: Bit) -> Bit { static let size = 3; b }",
    corrected_example: Some("fn sample(b: Bit) -> Bit { b }"),
    group: Group::Idiom,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A static local binding has no possible use in its remaining lexical scope.",
    rationale: "An unused static name can indicate an overlooked dimension or other compile-time input.",
    suggestion: "Review whether the binding is needed and preserve any static checks that are intentional.",
};

pub const UNUSED_STATIC_PARAMETER: Rule = Rule {
    id: "unused_static_parameter",
    example: "static fn sample[const size: Nat]() -> Nat { 2 }",
    corrected_example: Some("static fn sample[const _size: Nat]() -> Nat { 2 }"),
    group: Group::Idiom,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A static parameter has no possible use in the declaration's signature, requirements, or body.",
    rationale: "An unused parameter can obscure the inputs that specialize a declaration.",
    suggestion: "Review the parameter and any callers before changing the declaration's interface.",
};

pub const BIT_COMPLEMENTED_CONJUNCTIONS: Rule = Rule {
    id: "bit_complemented_conjunctions",
    example: "fn sample(a: Bit, b: Bit) -> Bit { (a and b) xor ((not b) and a) }",
    corrected_example: Some("fn sample(a: Bit, _b: Bit) -> Bit { a }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An xor combines two conjunctions with a shared Bit and opposite tests of another Bit.",
    rationale: "Exactly one of the complementary conjunctions holds whenever the shared Bit is one.",
    suggestion: "Use the shared Bit directly.",
};

pub const BIT_DUPLICATE_CONJUNCTION: Rule = Rule {
    id: "bit_duplicate_conjunction",
    example: "classical fn sample(a: Bit, b: Bit) -> Bit { (a and b) xor (b and a) }",
    corrected_example: Some("classical fn sample(_a: Bit, _b: Bit) -> Bit { 0 }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An xor combines the same conjunction of two local Bits twice.",
    rationale: "Conjunction is commutative and equal Bits cancel in xor.",
    suggestion: "Use Bit 0 for these local operands.",
};

pub const BIT_XOR_SHARED_OPERAND: Rule = Rule {
    id: "bit_xor_shared_operand",
    example: "fn sample(a: Bit, b: Bit, c: Bit) -> Bit { (a xor b) xor (c xor a) }",
    corrected_example: Some("fn sample(_a: Bit, b: Bit, c: Bit) -> Bit { b xor c }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Two nested xor expressions share a local Bit.",
    rationale: "Each local Bit that occurs in both pairs cancels.",
    suggestion: "Keep the xor of the remaining Bits, or use Bit 0 if both pairs cancel.",
};

pub const FINISH_UNIT_ROUND_TRIP: Rule = Rule {
    id: "finish_unit_round_trip",
    example: "fn sample() -> Unit { finish(unit(())) }",
    corrected_example: Some("fn sample() -> Unit { () }"),
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "The unit primitive creates a zero-axis owner immediately consumed by finish.",
    rationale: "Using a quantum Unit boundary in both directions can obscure a plain Unit result.",
    suggestion: "Use a Unit literal if the round trip is not intentional.",
};

pub const FRESH_BIT_IMMEDIATELY_CONSUMED: Rule = Rule {
    id: "fresh_bit_immediately_consumed",
    example: "observe fn sample() -> Bit { measure_z(init0()) }",
    corrected_example: None,
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A fresh Bit from the standard init0 definition is immediately measured or discarded.",
    rationale: "Immediate consumption can reveal that a planned operation was omitted.",
    suggestion: "Review whether the direct measurement or discard of the fresh owner is intentional.",
};

pub const IF_BIT_MASK: Rule = Rule {
    id: "if_bit_mask",
    example: "fn sample(select: Bit, value: Bit) -> Bit { if select { value } else { 0 } }",
    corrected_example: Some("fn sample(select: Bit, value: Bit) -> Bit { select and value }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "One branch returns a local Bit and the other returns zero.",
    rationale: "A conjunction expresses a Bit gated by the condition.",
    suggestion: "Combine the returned Bit with the condition or its negation, according to the branch.",
};

pub const IF_COMPLEMENTED_CONDITION: Rule = Rule {
    id: "if_complemented_condition",
    example: "fn sample(bit: Bit, a: Bit, b: Bit) -> Bit { if bit { if not bit { a } else { b } } else { a } }",
    corrected_example: Some(
        "fn sample(bit: Bit, a: Bit, b: Bit) -> Bit { if bit { b } else { a } }",
    ),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An inner conditional negates the Bit already tested by its enclosing branch.",
    rationale: "Entering the outer branch determines the value of the inner condition.",
    suggestion: "Use the selected inner block and preserve its statements and bindings.",
};

pub const LET_TUPLE_AND_RETURN: Rule = Rule {
    id: "let_tuple_and_return",
    example: "fn sample(x: Bit, y: Bit) -> (Bit, Bit) { let (a, b) = (x, y); (a, b) }",
    corrected_example: Some("fn sample(x: Bit, y: Bit) -> (Bit, Bit) { (x, y) }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "The block destructures its last bound value and reconstructs the same tuple.",
    rationale: "A tuple returned in the same shape and order can be returned directly.",
    suggestion: "Return the initializer once, preserving its evaluation and ownership transfers.",
};

pub const MATCH_VARIANT_IDENTITY: Rule = Rule {
    id: "match_variant_identity",
    example: "enum Mode { A, B }\nfn sample(mode: Mode) -> Mode { match mode { Mode::A => Mode::A, Mode::B => Mode::B } }",
    corrected_example: Some("enum Mode { A, B }\nfn sample(mode: Mode) -> Mode { mode }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Each arm of this exhaustive enum match returns its own variant.",
    rationale: "The match reproduces the selector without changing its value.",
    suggestion: "Use the selector directly and retain its evaluation.",
};

pub const MERGE_ADJACENT_IMPORTS: Rule = Rule {
    id: "merge_adjacent_imports",
    example: "use std::gate::x;\nuse std::gate::z;\nunitary fn sample(q: Q<Bit>) -> Q<Bit> { z(x(q)) }",
    corrected_example: Some(
        "use std::gate::{x, z};\nunitary fn sample(q: Q<Bit>) -> Q<Bit> { z(x(q)) }",
    ),
    group: Group::Idiom,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Consecutive imports with the same parent path and visibility are written separately.",
    rationale: "A grouped import keeps sibling declarations together.",
    suggestion: "Group these imports under their common parent path.",
};

pub const REDUNDANT_UNIT_STATEMENT: Rule = Rule {
    id: "redundant_unit_statement",
    example: "fn sample(bit: Bit) -> Bit { (); bit }",
    corrected_example: Some("fn sample(bit: Bit) -> Bit { bit }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A statement evaluates only a Unit literal.",
    rationale: "Evaluating this literal has no effects and its value is ignored.",
    suggestion: "Remove the Unit literal statement.",
};

pub const SHADOWED_BY_LITERAL_BINDING: Rule = Rule {
    id: "shadowed_by_literal_binding",
    example: "fn sample(bit: Bit) -> Bit { let bit = 0; bit }",
    corrected_example: Some("fn sample(_input: Bit) -> Bit { let bit = 0; bit }"),
    group: Group::Idiom,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A Bit or Unit literal is assigned a name that already denotes a runtime binding.",
    rationale: "The new literal hides the previous binding without reading it.",
    suggestion: "Use a distinct name if both bindings should be visible.",
};

pub const SINGLE_MEMBER_IMPORT_GROUP: Rule = Rule {
    id: "single_member_import_group",
    example: "use std::gate::{x};\nunitary fn sample(q: Q<Bit>) -> Q<Bit> { x(q) }",
    corrected_example: Some("use std::gate::x;\nunitary fn sample(q: Q<Bit>) -> Q<Bit> { x(q) }"),
    group: Group::Idiom,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A braced import statement contains a single written leaf.",
    rationale: "A direct import is easier to read when a group has one member.",
    suggestion: "Use the direct import path and retain any comments.",
};

pub const SPLIT_JOIN_ROUND_TRIP: Rule = Rule {
    id: "split_join_round_trip",
    example: "fn sample(a: Q<Bit>, b: Q<Bit>) -> (Q<Bit>, Q<Bit>) { split(join(a, b)) }",
    corrected_example: Some("fn sample(a: Q<Bit>, b: Q<Bit>) -> (Q<Bit>, Q<Bit>) { (a, b) }"),
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "The split primitive immediately separates the owners passed to join.",
    rationale: "A temporary owned register adds a structural step when the separate owners are needed.",
    suggestion: "Return the owners together in their original order, evaluating each input once.",
};

pub const STATIC_FACTOR_COMMON_NAT: Rule = Rule {
    id: "static_factor_common_nat",
    example: "static fn sample[const n: Nat]() -> Nat { n * 2 + 3 * n }",
    corrected_example: Some("static fn sample[const n: Nat]() -> Nat { n * 5 }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A sum combines two positive literal multiples of the same static natural.",
    rationale: "Factoring these terms retains the same checked unsigned arithmetic boundary.",
    suggestion: "Multiply the common natural by the sum of the two coefficients.",
};

pub const STATIC_OFFSET_CANCELLATION: Rule = Rule {
    id: "static_offset_cancellation",
    example: "static fn sample[const n: Nat]() -> Nat { (n + 2) - 2 }",
    corrected_example: None,
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A nonzero literal offset is applied to a static natural and then reversed.",
    rationale: "The original natural is recovered whenever the intermediate arithmetic succeeds.",
    suggestion: "Review the offset operations and preserve their overflow or underflow checks.",
};

pub const STATIC_SHIFTED_COMPARISON: Rule = Rule {
    id: "static_shifted_comparison",
    example: "fn sample[const n: Nat](b: Bit) -> Bit { if static n < n + 1 { b } else { not b } }",
    corrected_example: None,
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An if static compares a natural name with the same natural shifted by a nonzero literal.",
    rationale: "The shift fixes the ordering when the shifted value is defined.",
    suggestion: "Review the fixed branch and preserve the checked arithmetic that computes the offset.",
};

pub const SYMBOLIC_EMPTY_STATIC_FOLD: Rule = Rule {
    id: "symbolic_empty_static_fold",
    example: "fn sample[const n: Nat](bit: Bit) -> Bit { for static _i in n..n carry state = bit { yield not state; } }",
    corrected_example: Some("fn sample[const _n: Nat](bit: Bit) -> Bit { bit }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Both ends of a static fold range refer to the same visible natural.",
    rationale: "A half-open range with equal bounds has no iterations.",
    suggestion: "Use the initial carry once if the empty range is intentional.",
};

pub const SYMBOLIC_SINGLE_ITERATION_STATIC_FOLD: Rule = Rule {
    id: "symbolic_single_iteration_static_fold",
    example: "fn sample[const n: Nat](bit: Bit) -> Bit { for static _i in n..n + 1 carry state = bit { yield not state; } }",
    corrected_example: None,
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "One bound of a static fold differs from the other by one around the same natural.",
    rationale: "The fold executes one iteration whenever its bounds are defined.",
    suggestion: "Review the single iteration and preserve bound checks and carry evaluation.",
};

pub const TRIVIAL_STATIC_REQUIREMENT: Rule = Rule {
    id: "trivial_static_requirement",
    example: "fn sample[const n: Nat](b: Bit) -> Bit requires 1 <= 2 { b }",
    corrected_example: Some("fn sample[const n: Nat](b: Bit) -> Bit { b }"),
    group: Group::Idiom,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A static requirement compares two concrete naturals and always holds.",
    rationale: "An unconditional requirement can obscure the real constraints on the declaration.",
    suggestion: "Remove the requirement if it is not intentional documentation.",
};

pub const UNCHANGED_STATIC_TUPLE_CARRY: Rule = Rule {
    id: "unchanged_static_tuple_carry",
    example: "fn sample(a: Bit, b: Bit) -> (Bit, Bit) { for static _i in 0..2 carry (x, y) = (a, b) { yield (x, y); } }",
    corrected_example: Some("fn sample(a: Bit, b: Bit) -> (Bit, Bit) { (a, b) }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Every iteration of a nonempty literal-range static fold reconstructs its tuple carry unchanged.",
    rationale: "A statement-free carry that retains its shape and order does not change across iterations.",
    suggestion: "Return the initial carry once if the fold is unnecessary.",
};

pub const UNUSED_CLASSICAL_LOCAL: Rule = Rule {
    id: "unused_classical_local",
    example: "fn sample(b: Bit) -> Bit { let unused = not b; b }",
    corrected_example: Some("fn sample(b: Bit) -> Bit { let _unused = not b; b }"),
    group: Group::Idiom,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A locally bound Bit or Unit with a recognized initializer has no use before its binding ends.",
    rationale: "An unused binding can conceal a missing result or a deliberate side effect.",
    suggestion: "Use the value or mark the binding as intentional, preserving any evaluation and quantum operations.",
};

pub const ADJOINT_OF_STANDARD_INVOLUTION: Rule = Rule {
    id: "adjoint_of_standard_involution",
    example: "unitary fn sample(q: Q<Bit>) -> Q<Bit> { adjoint(x)(q) }",
    corrected_example: Some("unitary fn sample(q: Q<Bit>) -> Q<Bit> { x(q) }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An adjoint names the standard X or Z gate as its operand.",
    rationale: "The bundled X and Z gates are their own adjoints with their exact phase.",
    suggestion: "Use the same gate without the adjoint if the explicit inverse is unnecessary.",
};

pub const IF_BIT_OR: Rule = Rule {
    id: "if_bit_or",
    example: "fn sample(a: Bit, b: Bit) -> Bit { if a { 1 } else { b } }",
    corrected_example: Some("fn sample(a: Bit, b: Bit) -> Bit { not (not a and not b) }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A Bit conditional computes a disjunction of two distinct local Bits, with one possibly negated.",
    rationale: "Two local Bit reads can express this result directly with negation and conjunction.",
    suggestion: "Use De Morgan's law if a Bit expression makes the condition clearer.",
};

pub const POWER_OF_STANDARD_INVOLUTION: Rule = Rule {
    id: "power_of_standard_involution",
    example: "unitary fn sample(q: Q<Bit>) -> Q<Bit> { power(z, 3)(q) }",
    corrected_example: Some("unitary fn sample(q: Q<Bit>) -> Q<Bit> { z(q) }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A literal power greater than one repeats the standard X or Z gate.",
    rationale: "Applying the same bundled involution twice gives the identity with exact phase.",
    suggestion: "Consider using one application for an odd count or the identity for an even count. Preserve input evaluation and ownership.",
};

pub const REDUNDANT_STANDARD_IDENTITY: Rule = Rule {
    id: "redundant_standard_identity",
    example: "unitary fn sample(q: Q<Bit>) -> Q<Bit> { std::gate::id[type(Bit)](q) }",
    corrected_example: Some("unitary fn sample(q: Q<Bit>) -> Q<Bit> { q }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A direct call applies the bundled identity gate to a quantum input.",
    rationale: "The identity returns the input unchanged, including its Basis tree and exact phase.",
    suggestion: "If the identity is unnecessary, return or pass its input directly while preserving evaluation and ownership.",
};

pub const REFLEXIVE_STATIC_REQUIREMENT: Rule = Rule {
    id: "reflexive_static_requirement",
    example: "fn sample[const n: Nat](b: Bit) -> Bit requires n <= n { b }",
    corrected_example: Some("fn sample[const n: Nat](b: Bit) -> Bit { b }"),
    group: Group::Idiom,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "This requirement compares the same static natural with a reflexive operator.",
    rationale: "Equality and non-strict ordering hold when both operands are the same natural.",
    suggestion: "Remove the requirement if it is not intentional documentation.",
};

pub const SCALED_STATIC_COMPARISON: Rule = Rule {
    id: "scaled_static_comparison",
    example: "fn sample[const n: Nat, const m: Nat](b: Bit) -> Bit { if static 2 * n < m * 2 { b } else { not b } }",
    corrected_example: None,
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Both sides of a static comparison multiply a natural by the same literal greater than one.",
    rationale: "Multiplying both operands by the same positive factor preserves their ordering when both products are defined.",
    suggestion: "Compare the unscaled naturals if the multiplication and its overflow checks are unnecessary.",
};

pub const BIT_CONDITIONAL_SELECT: Rule = Rule {
    id: "bit_conditional_select",
    example: "fn sample(select: Bit, a: Bit, b: Bit) -> Bit { (select and a) xor (not select and b) }",
    corrected_example: Some(
        "fn sample(select: Bit, a: Bit, b: Bit) -> Bit { if select { a } else { b } }",
    ),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Two Bit conjunctions under xor use opposite tests to select between distinct local Bits.",
    rationale: "Exactly one conjunction contributes its payload. A conditional can show the two choices directly.",
    suggestion: "Use an if expression to select the two local Bits if this makes the intent clearer.",
};

pub const REPEATED_STANDARD_INVOLUTION: Rule = Rule {
    id: "repeated_standard_involution",
    example: "unitary fn sample(q: Q<Bit>) -> Q<Bit> { x(std::gate::x(q)) }",
    corrected_example: Some("unitary fn sample(q: Q<Bit>) -> Q<Bit> { q }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A run of nested calls repeats the same bundled X or Z gate.",
    rationale: "Two successive applications of the same bundled involution give the identity, including its exact phase.",
    suggestion: "Evaluate the innermost input once and retain one application for an odd count. Preserve ownership.",
};

pub const ADJOINT_OF_STANDARD_PHASE: Rule = Rule {
    id: "adjoint_of_standard_phase",
    example: "unitary fn sample(q: Q<Bit>) -> Q<Bit> { adjoint(std::gate::s)(q) }",
    corrected_example: Some("unitary fn sample(q: Q<Bit>) -> Q<Bit> { std::gate::sdg(q) }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An adjoint names a bundled S, T, Sdg or Tdg gate.",
    rationale: "Each gate has a named inverse with exactly the same phase as the adjoint.",
    suggestion: "Consider the named inverse from std::gate. Use its qualified name if a local definition shadows it.",
};

pub const INVERSE_STANDARD_PHASES: Rule = Rule {
    id: "inverse_standard_phases",
    example: "unitary fn sample(q: Q<Bit>) -> Q<Bit> { std::gate::tdg(t(q)) }",
    corrected_example: Some("unitary fn sample(q: Q<Bit>) -> Q<Bit> { q }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Nested bundled phase gates form an inverse pair.",
    rationale: "S and Sdg cancel in either order, as do T and Tdg. No scalar phase remains.",
    suggestion: "Keep the inner input exactly once, preserving its evaluation and ownership.",
};

pub const REPEATED_STANDARD_PHASE: Rule = Rule {
    id: "repeated_standard_phase",
    example: "unitary fn sample(q: Q<Bit>) -> Q<Bit> { t(t(q)) }",
    corrected_example: Some("unitary fn sample(q: Q<Bit>) -> Q<Bit> { std::gate::s(q) }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Consecutive nested calls apply the same bundled S, T, Sdg or Tdg gate.",
    rationale: "The exact phase depends only on the total number of eighth turns modulo eight. Seven T gates give Tdg.",
    suggestion: "Consider the shorter sequence on the original input. Preserve the input once when the sequence gives identity.",
};

pub const POWER_OF_STANDARD_PHASE: Rule = Rule {
    id: "power_of_standard_phase",
    example: "unitary fn sample(q: Q<Bit>) -> Q<Bit> { power(t, 4)(q) }",
    corrected_example: Some("unitary fn sample(q: Q<Bit>) -> Q<Bit> { std::gate::z(q) }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A literal power of a bundled phase gate reduces to the identity or one named gate.",
    rationale: "S and Sdg have period four. T and Tdg have period eight. These periods include the exact scalar phase.",
    suggestion: "Use the indicated gate or preserve the input directly for identity. Retain any required operation signature and input evaluation.",
};

pub const REPEATED_HADAMARD: Rule = Rule {
    id: "repeated_hadamard",
    example: "unitary fn sample(q: Q<Bit>) -> Q<Bit> { h(h(q)) }",
    corrected_example: Some("unitary fn sample(q: Q<Bit>) -> Q<Bit> { q }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A run of at least two primitive Hadamard calls acts on one input.",
    rationale: "An even number of Hadamards gives the identity. An odd number leaves one Hadamard.",
    suggestion: "Evaluate the input once. Retain one Hadamard for an odd count.",
};

pub const HADAMARD_CONJUGATION: Rule = Rule {
    id: "hadamard_conjugation",
    example: "unitary fn sample(q: Q<Bit>) -> Q<Bit> { h(z(h(q))) }",
    corrected_example: Some("unitary fn sample(q: Q<Bit>) -> Q<Bit> { std::gate::x(q) }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Two primitive Hadamards enclose a bundled X or Z gate.",
    rationale: "Conjugating X by H gives Z and conjugating Z by H gives X, with no scalar phase.",
    suggestion: "Use the corresponding bundled gate unless the explicit basis changes explain the circuit.",
};

pub const PHASE_ON_FRESH_ZERO: Rule = Rule {
    id: "phase_on_fresh_zero",
    example: "observe fn sample() -> Bit { measure_z(h(t(init0()))) }",
    corrected_example: Some("observe fn sample() -> Bit { measure_z(h(init0())) }"),
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A bundled diagonal phase gate acts directly on a fresh standard zero.",
    rationale: "Z, S, Sdg, T and Tdg preserve the computational basis state |0> with coefficient one.",
    suggestion: "Keep the preparation. Check whether a basis change was intended before the phase gate.",
};

pub const PHASE_BEFORE_Z_MEASUREMENT: Rule = Rule {
    id: "phase_before_z_measurement",
    example: "observe fn sample(q: Q<Bit>) -> Bit { measure_z(t(q)) }",
    corrected_example: Some("observe fn sample(q: Q<Bit>) -> Bit { measure_z(q) }"),
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A Z measurement immediately consumes the result of a bundled diagonal phase gate.",
    rationale: "The phase does not change the Z outcome probabilities. A missing basis change can hide an intended interference effect.",
    suggestion: "Check the readout basis. Preserve the measurement, input evaluation and any separate circuit obligations.",
};

pub const BIT_EQUALITY_PRODUCTS: Rule = Rule {
    id: "bit_equality_products",
    example: "fn sample(a: Bit, b: Bit) -> Bit { (a and b) xor (not a and not b) }",
    corrected_example: Some("fn sample(a: Bit, b: Bit) -> Bit { not (a xor b) }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Two exclusive products test whether distinct local Bits are equal.",
    rationale: "Only the all-zero and all-one assignments satisfy these products.",
    suggestion: "Use not (a xor b) if equality is the intended test.",
};

pub const BIT_INEQUALITY_PRODUCTS: Rule = Rule {
    id: "bit_inequality_products",
    example: "fn sample(a: Bit, b: Bit) -> Bit { (a and not b) xor (not a and b) }",
    corrected_example: Some("fn sample(a: Bit, b: Bit) -> Bit { a xor b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Two exclusive products test whether distinct local Bits differ.",
    rationale: "The products cover precisely the two assignments with different values.",
    suggestion: "Use a xor b to express the test directly.",
};

pub const GATE_BEFORE_DISCARD: Rule = Rule {
    id: "gate_before_discard",
    example: "observe fn sample(q: Q<Bit>) -> Unit { discard(h(q)) }",
    corrected_example: Some("observe fn sample(q: Q<Bit>) -> Unit { discard(q) }"),
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A local single-qubit unitary acts immediately before discard.",
    rationale: "Tracing out a wire removes any local unitary applied only to that wire, even when it is entangled. The input and the discard still matter.",
    suggestion: "Check whether a measurement was intended. Otherwise preserve discard and evaluate its original gate input once.",
};

pub const MIXED_STANDARD_PHASES: Rule = Rule {
    id: "mixed_standard_phases",
    example: "unitary fn sample(q: Q<Bit>) -> Q<Bit> { std::gate::s(std::gate::tdg(q)) }",
    corrected_example: Some("unitary fn sample(q: Q<Bit>) -> Q<Bit> { t(q) }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Two different bundled phase gates combine into one named phase gate.",
    rationale: "Their eighth turns add modulo eight with coefficient one on zero. The reduction retains the exact scalar phase.",
    suggestion: "Consider the indicated bundled phase gate and preserve evaluation of the input.",
};

pub const PHASE_SANDWICH: Rule = Rule {
    id: "phase_sandwich",
    example: "unitary fn sample(q: Q<Bit>) -> Q<Bit> { t(x(t(q))) }",
    corrected_example: Some("unitary fn sample(q: Q<Bit>) -> Q<Bit> { global_phase_eighth(x(q)) }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Identical bundled phase gates enclose a bundled X.",
    rationale: "The two basis states acquire the same scalar because X exchanges zero and one. That scalar can change interference under control.",
    suggestion: "Keep the indicated scalar with X. Replacing the entire expression by X alone changes the exact operation.",
};

pub const X_BEFORE_Z_MEASUREMENT: Rule = Rule {
    id: "x_before_z_measurement",
    example: "observe fn sample(q: Q<Bit>) -> Bit { measure_z(x(q)) }",
    corrected_example: Some("observe fn sample(q: Q<Bit>) -> Bit { not measure_z(q) }"),
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A bundled X immediately precedes a primitive Z measurement.",
    rationale: "X exchanges the two readout labels. Complementing the measured Bit preserves the outcome and its correlations with other wires.",
    suggestion: "If the flip only relabels readout, consider negating the measured Bit. Keep a single measurement of the original input.",
};

pub const X_CONJUGATED_PHASE: Rule = Rule {
    id: "x_conjugated_phase",
    example: "unitary fn sample(q: Q<Bit>) -> Q<Bit> { x(t(x(q))) }",
    corrected_example: Some(
        "unitary fn sample(q: Q<Bit>) -> Q<Bit> { global_phase_eighth(std::gate::tdg(q)) }",
    ),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Two bundled X gates enclose a bundled phase gate.",
    rationale: "Conjugation exchanges the diagonal entries. Factoring out the new first entry leaves the inverse phase gate. A controlled use can observe the scalar.",
    suggestion: "Keep the indicated scalar when using the inverse phase gate, including under coherent control.",
};

pub const X_ON_FRESH_PLUS: Rule = Rule {
    id: "x_on_fresh_plus",
    example: "isometry fn sample() -> Q<Bit> { x(h(init0())) }",
    corrected_example: Some("isometry fn sample() -> Q<Bit> { h(init0()) }"),
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A bundled X acts directly on a fresh plus state.",
    rationale: "Hadamard on a fresh zero prepares the positive X eigenstate. X preserves that state with coefficient one.",
    suggestion: "Keep the preparation and consider omitting X. Check whether a different basis or sign was intended.",
};

pub const BIT_CONFLICTING_PRODUCTS: Rule = Rule {
    id: "bit_conflicting_products",
    example: "fn sample(a: Bit, b: Bit, c: Bit) -> Bit { (a and b) and (not a and c) }",
    corrected_example: Some("fn sample(_a: Bit, _b: Bit, _c: Bit) -> Bit { 0 }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Two conjunctions joined by and require opposite values of the same local Bit.",
    rationale: "The two masks cannot both be set. Their conjunction always returns zero.",
    suggestion: "Check the polarity of the shared Bit and whether the masks should be combined with xor. Use zero if the constant result is intentional.",
};

pub const BIT_REPEATED_PAIR: Rule = Rule {
    id: "bit_repeated_pair",
    example: "fn sample(a: Bit, b: Bit) -> Bit { (a xor b) and (b xor a) }",
    corrected_example: Some("fn sample(a: Bit, b: Bit) -> Bit { a xor b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Both sides of and compute the same two-Bit expression.",
    rationale: "Swapping the operands of and or xor preserves the result. Testing that result twice adds no constraint.",
    suggestion: "Check whether the second pair should use different inputs. Otherwise keep one copy of the expression.",
};

pub const BIT_XOR_NESTED_COMPLEMENT: Rule = Rule {
    id: "bit_xor_nested_complement",
    example: "fn sample(a: Bit, b: Bit) -> Bit { a xor (b xor not a) }",
    corrected_example: Some("fn sample(_a: Bit, b: Bit) -> Bit { not b }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A three-term xor includes a local Bit and its complement.",
    rationale: "A Bit and its complement contribute one to the parity, which flips the remaining Bit.",
    suggestion: "Check the repeated input. Use the negation of the remaining Bit if the flip is intentional.",
};

pub const PHASE_ON_FRESH_ONE: Rule = Rule {
    id: "phase_on_fresh_one",
    example: "isometry fn sample() -> Q<Bit> { t(x(init0())) }",
    corrected_example: Some("isometry fn sample() -> Q<Bit> { global_phase_eighth(x(init0())) }"),
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A bundled phase gate acts on a freshly prepared one.",
    rationale: "The input has only a one component. The gate multiplies the whole state by a known scalar, which can affect coherent interference.",
    suggestion: "Check whether a superposition was intended. Preserve the reported scalar and the preparation when simplifying.",
};

pub const X_BEFORE_X_MEASUREMENT: Rule = Rule {
    id: "x_before_x_measurement",
    example: "observe fn sample(q: Q<Bit>) -> Bit { measure_z(h(x(q))) }",
    corrected_example: Some("observe fn sample(q: Q<Bit>) -> Bit { measure_z(h(q)) }"),
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A bundled X immediately precedes an X-basis measurement.",
    rationale: "Hadamard moves X to a diagonal Z before readout. The outcome probabilities and conditional states of retained wires are unchanged.",
    suggestion: "Check the intended basis. Consider omitting X while keeping the Hadamard and measuring the original input once.",
};

pub const Z_BEFORE_X_MEASUREMENT: Rule = Rule {
    id: "z_before_x_measurement",
    example: "observe fn sample(q: Q<Bit>) -> Bit { measure_z(h(z(q))) }",
    corrected_example: Some("observe fn sample(q: Q<Bit>) -> Bit { not measure_z(h(q)) }"),
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A bundled Z immediately precedes an X-basis measurement.",
    rationale: "Hadamard moves Z to an X before readout. This exchanges the outcome labels, including their correlations with retained wires.",
    suggestion: "If the label swap is intentional, consider negating the measured Bit. Keep the Hadamard and measure the original input once.",
};

pub const BIT_MASKED_PARITY: Rule = Rule {
    id: "bit_masked_parity",
    example: "fn sample(a: Bit, b: Bit) -> Bit { (a and b) and (b xor a) }",
    corrected_example: Some("fn sample(_a: Bit, _b: Bit) -> Bit { 0 }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A product is masked by the parity of the same two local Bits.",
    rationale: "The product admits just one assignment. The parity is fixed on that assignment even when either input is negated.",
    suggestion: "Use zero when the parity excludes the product. Otherwise keep just the product.",
};

pub const BIT_OPPOSITE_PARITIES: Rule = Rule {
    id: "bit_opposite_parities",
    example: "fn sample(a: Bit, b: Bit) -> Bit { (a xor b) xor (not b xor a) }",
    corrected_example: Some("fn sample(_a: Bit, _b: Bit) -> Bit { 1 }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Two parities of the same local Bits are opposite.",
    rationale: "An odd number of polarity changes complements a parity. Combining the two results gives a constant.",
    suggestion: "Check the polarities. Opposite parities have conjunction zero and exclusive disjunction one.",
};

pub const BIT_OVERLAPPING_PRODUCTS: Rule = Rule {
    id: "bit_overlapping_products",
    example: "fn sample(a: Bit, b: Bit, c: Bit) -> Bit { (a and b) and (c and a) }",
    corrected_example: Some("fn sample(a: Bit, b: Bit, c: Bit) -> Bit { (a and b) and c }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Two conjoined products test one shared local Bit with the same polarity.",
    rationale: "A repeated test of the same local Bit cannot narrow the set of accepted assignments.",
    suggestion: "Keep the common test once and retain both other conditions.",
};

pub const BIT_PRODUCT_XOR_PARITY: Rule = Rule {
    id: "bit_product_xor_parity",
    example: "fn sample(a: Bit, b: Bit) -> Bit { (a and b) xor (a xor b) }",
    corrected_example: Some("fn sample(a: Bit, b: Bit) -> Bit { not (not a and not b) }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A product is combined with a parity of the same two local Bits by xor.",
    rationale: "With matching polarities this selects either or both product literals. Complementing the parity reverses the result.",
    suggestion: "Review the reported disjunction or its complement. Use a direct expression if that makes the intended test clearer.",
};

pub const DISCARD_AFTER_RESET: Rule = Rule {
    id: "discard_after_reset",
    example: "observe fn sample(q: Q<Bit>) -> Unit { discard(std::state::reset(q)) }",
    corrected_example: Some("observe fn sample(q: Q<Bit>) -> Unit { discard(q) }"),
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A newly reset Bit is immediately discarded.",
    rationale: "Reset consumes its input and prepares an independent zero. The second discard only consumes that new zero.",
    suggestion: "Discard the original input once. Preserve any work that produces it.",
};

pub const GATE_BEFORE_RESET: Rule = Rule {
    id: "gate_before_reset",
    example: "observe fn sample(q: Q<Bit>) -> Q<Bit> { std::state::reset(h(q)) }",
    corrected_example: Some("observe fn sample(q: Q<Bit>) -> Q<Bit> { std::state::reset(q) }"),
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A known one-wire gate acts immediately before reset.",
    rationale: "Reset discards the entire input wire. A local unitary on that wire cannot change the reduced state of the retained wires.",
    suggestion: "Check whether the gate belongs after reset. If it is redundant, keep the reset and evaluate its original input once.",
};

pub const HADAMARD_BETWEEN_PAULIS: Rule = Rule {
    id: "hadamard_between_paulis",
    example: "unitary fn sample(q: Q<Bit>) -> Q<Bit> { x(h(z(q))) }",
    corrected_example: Some("unitary fn sample(q: Q<Bit>) -> Q<Bit> { h(q) }"),
    group: Group::Complexity,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A Hadamard is enclosed by one bundled X and one bundled Z.",
    rationale: "The identities X H Z = H and Z H X = H hold with the exact scalar phase. Equal outer gates do not obey this identity.",
    suggestion: "Keep the single Hadamard on the original input if the outer gates are unnecessary.",
};

pub const MEASURE_AFTER_RESET: Rule = Rule {
    id: "measure_after_reset",
    example: "observe fn sample(q: Q<Bit>) -> Bit { measure_z(std::state::reset(q)) }",
    corrected_example: Some("observe fn sample(q: Q<Bit>) -> Bit { discard(q); 0 }"),
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A Z measurement immediately consumes a reset Bit.",
    rationale: "Reset discards the incoming wire and prepares an independent zero. Its Z readout is always zero, even for an entangled input.",
    suggestion: "Check whether the incoming state was meant to be measured. For a fixed zero, explicitly discard the input once before returning zero.",
};

pub const PAULI_BEFORE_Y_MEASUREMENT: Rule = Rule {
    id: "pauli_before_y_measurement",
    example: "observe fn sample(q: Q<Bit>) -> Bit { measure_z(h(std::gate::sdg(x(q)))) }",
    corrected_example: Some(
        "observe fn sample(q: Q<Bit>) -> Bit { not measure_z(h(std::gate::sdg(q))) }",
    ),
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A bundled X or Z immediately precedes a Y-basis readout.",
    rationale: "X and Z both exchange the labels of a Y measurement. The same holds for the opposite convention using S in place of Sdg.",
    suggestion: "Keep the phase gate and Hadamard in their original order. To preserve the labels, negate the single measured Bit if removing the Pauli.",
};

pub const REPEATED_RESET: Rule = Rule {
    id: "repeated_reset",
    example: "observe fn sample(q: Q<Bit>) -> Q<Bit> { std::state::reset(std::state::reset(q)) }",
    corrected_example: Some("observe fn sample(q: Q<Bit>) -> Q<Bit> { std::state::reset(q) }"),
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "A Bit is reset repeatedly with no intervening use.",
    rationale: "Only the first reset discards the original input. Each following reset replaces a fresh zero with another independent zero.",
    suggestion: "Keep one reset of the original input, including its discard.",
};

pub const RESET_ON_FRESH_ZERO: Rule = Rule {
    id: "reset_on_fresh_zero",
    example: "observe fn sample() -> Q<Bit> { std::state::reset(init0()) }",
    corrected_example: Some("isometry fn sample() -> Q<Bit> { init0() }"),
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "Reset immediately consumes a fresh standard zero.",
    rationale: "The freshly prepared wire is already an independent zero. Reset would discard it and prepare another.",
    suggestion: "Consider preparing the zero once. Review the declared effect and resource contract before changing the function.",
};

pub const SCALAR_BEFORE_OBSERVATION: Rule = Rule {
    id: "scalar_before_observation",
    example: "observe fn sample(q: Q<Bit>) -> Bit { measure_z(global_phase_eighth(q)) }",
    corrected_example: Some("observe fn sample(q: Q<Bit>) -> Bit { measure_z(q) }"),
    group: Group::Resource,
    promotion: Promotion::Advisory,
    default_severity: "allow",
    description: "An unconditional scalar phase immediately precedes measurement, discard or reset.",
    rationale: "A whole-state phase cancels in each observation branch. A controlled phase can change interference and falls outside this rule.",
    suggestion: "Keep the observation and its input. Only consider removing the immediate unconditional scalar. Preserve phases inside coherent operations.",
};

// Sorted by diagnostic ID for deterministic enumeration and lookup.
pub const RULES: [Rule; 118] = [
    ABSOLUTE_PATHS,
    ADJOINT_OF_STANDARD_INVOLUTION,
    ADJOINT_OF_STANDARD_PHASE,
    BIT_ANNIHILATOR,
    BIT_COMPLEMENT,
    BIT_COMPLEMENTED_CONJUNCTIONS,
    BIT_CONDITIONAL_SELECT,
    BIT_CONFLICTING_PRODUCTS,
    BIT_DUPLICATE_CONJUNCTION,
    BIT_EQUALITY_PRODUCTS,
    BIT_FACTOR_COMMON_OPERAND,
    BIT_IDENTITY,
    BIT_INEQUALITY_PRODUCTS,
    BIT_MASKED_PARITY,
    BIT_MIXED_ABSORPTION,
    BIT_NESTED_COMPLEMENT,
    BIT_OPPOSITE_PARITIES,
    BIT_OVERLAPPING_PRODUCTS,
    BIT_PRODUCT_XOR_PARITY,
    BIT_REPEATED_PAIR,
    BIT_XOR_NEGATED_OPERANDS,
    BIT_XOR_NESTED_COMPLEMENT,
    BIT_XOR_ONE,
    BIT_XOR_SHARED_OPERAND,
    COHERENT_SAME_ARMS,
    DISCARD_AFTER_RESET,
    DOUBLE_INVERSE,
    DOUBLE_NEGATION,
    EMPTY_STATIC_FOLD,
    EQ_OP,
    FINISH_UNIT_ROUND_TRIP,
    FRESH_BIT_IMMEDIATELY_CONSUMED,
    GATE_BEFORE_DISCARD,
    GATE_BEFORE_RESET,
    HADAMARD_BETWEEN_PAULIS,
    HADAMARD_CONJUGATION,
    IF_BIT_MASK,
    IF_BIT_OR,
    IF_BIT_XOR,
    IF_COMPLEMENTED_CONDITION,
    IF_FIXED_BIT_RESULT,
    IF_KNOWN_BIT_BRANCH,
    IF_NOT_ELSE,
    IF_REPEATED_CONDITION,
    IF_SAME_THEN_ELSE,
    IMMEDIATE_RECORD_PROJECTION,
    INVERSE_STANDARD_PHASES,
    LET_AND_RETURN,
    LET_TUPLE_AND_RETURN,
    LET_UNDERSCORE_UNTYPED,
    LET_UNIT_VALUE,
    LITERAL_BIT_EXPRESSION,
    LITERAL_IF_CONDITION,
    LITERAL_MATCH_SCRUTINEE,
    LITERAL_STATIC_ARITHMETIC,
    LITERAL_STATIC_IF_CONDITION,
    MATCH_SAME_ARMS,
    MATCH_VARIANT_IDENTITY,
    MEASURE_AFTER_RESET,
    MERGE_ADJACENT_IMPORTS,
    MIXED_STANDARD_PHASES,
    NEEDLESS_BOOL,
    NESTED_BIT_REPETITION,
    NESTED_LITERAL_STATIC_ARITHMETIC,
    PAULI_BEFORE_Y_MEASUREMENT,
    PHASE_BEFORE_Z_MEASUREMENT,
    PHASE_ON_FRESH_ONE,
    PHASE_ON_FRESH_ZERO,
    PHASE_SANDWICH,
    POWER_OF_STANDARD_INVOLUTION,
    POWER_OF_STANDARD_PHASE,
    REDUNDANT_LOCALS,
    REDUNDANT_REPEAT_ONE,
    REDUNDANT_REPEAT_ZERO,
    REDUNDANT_STANDARD_IDENTITY,
    REDUNDANT_STATIC_ARITHMETIC,
    REDUNDANT_STATIC_COMPARISON,
    REDUNDANT_UNIT_STATEMENT,
    REFLEXIVE_STATIC_REQUIREMENT,
    REPEATED_HADAMARD,
    REPEATED_RESET,
    REPEATED_STANDARD_INVOLUTION,
    REPEATED_STANDARD_PHASE,
    RESET_ON_FRESH_ZERO,
    SCALAR_BEFORE_OBSERVATION,
    SCALED_STATIC_COMPARISON,
    SHADOWED_BY_LITERAL_BINDING,
    SINGLE_ARM_MATCH,
    SINGLE_ITERATION_STATIC_FOLD,
    SINGLE_MEMBER_IMPORT_GROUP,
    SPLIT_JOIN_ROUND_TRIP,
    STATIC_AFFINE_COMPARISON,
    STATIC_FACTOR_COMMON_NAT,
    STATIC_IF_SAME_RESULT,
    STATIC_MULTIPLY_ZERO,
    STATIC_NAT_UPPER_BOUND_COMPARISON,
    STATIC_NAT_ZERO_COMPARISON,
    STATIC_OFFSET_CANCELLATION,
    STATIC_REPEATED_ADDEND,
    STATIC_SELF_SUBTRACTION,
    STATIC_SHIFTED_COMPARISON,
    SYMBOLIC_EMPTY_STATIC_FOLD,
    SYMBOLIC_SINGLE_ITERATION_STATIC_FOLD,
    TRIVIAL_STATIC_REQUIREMENT,
    UNCHANGED_STATIC_FOLD_CARRY,
    UNCHANGED_STATIC_TUPLE_CARRY,
    UNIT_ARG,
    UNUSED_CLASSICAL_LOCAL,
    UNUSED_CLASSICAL_PARAMETER,
    UNUSED_IMPORT,
    UNUSED_STATIC_FOLD_INDEX,
    UNUSED_STATIC_LOCAL,
    UNUSED_STATIC_PARAMETER,
    X_BEFORE_X_MEASUREMENT,
    X_BEFORE_Z_MEASUREMENT,
    X_CONJUGATED_PHASE,
    X_ON_FRESH_PLUS,
    Z_BEFORE_X_MEASUREMENT,
];

pub fn find(id: &str) -> Option<&'static Rule> {
    RULES.iter().find(|rule| rule.id == id)
}

impl Rule {
    pub fn requires_check(&self) -> bool {
        matches!(
            self.id,
            "absolute_paths"
                | "adjoint_of_standard_involution"
                | "adjoint_of_standard_phase"
                | "discard_after_reset"
                | "finish_unit_round_trip"
                | "fresh_bit_immediately_consumed"
                | "gate_before_discard"
                | "gate_before_reset"
                | "hadamard_between_paulis"
                | "hadamard_conjugation"
                | "inverse_standard_phases"
                | "let_unit_value"
                | "measure_after_reset"
                | "mixed_standard_phases"
                | "pauli_before_y_measurement"
                | "phase_before_z_measurement"
                | "phase_on_fresh_one"
                | "phase_on_fresh_zero"
                | "phase_sandwich"
                | "power_of_standard_involution"
                | "power_of_standard_phase"
                | "redundant_standard_identity"
                | "repeated_hadamard"
                | "repeated_reset"
                | "repeated_standard_involution"
                | "repeated_standard_phase"
                | "reset_on_fresh_zero"
                | "scalar_before_observation"
                | "split_join_round_trip"
                | "unit_arg"
                | "x_before_x_measurement"
                | "x_before_z_measurement"
                | "x_conjugated_phase"
                | "x_on_fresh_plus"
                | "z_before_x_measurement"
        )
    }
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
        "rules": RULES.iter().map(|rule| {
            let mut value = serde_json::json!(rule);
            value["requires_check"] = rule.requires_check().into();
            value
        }).collect::<Vec<_>>(),
    })
}
