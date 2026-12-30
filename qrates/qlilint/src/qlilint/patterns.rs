//! Narrow patterns over local syntax and, when available, checked names.

use super::{
    BindingKind, BitExpr, Block, Compare, Expr, ExprKind, Finding, NatKind, Natural, Ordering,
    Pattern, PatternKind, Predicate, SimpleResult, Span, StaticOp, StaticOpKind, TokenKind,
    UseDecl, Visitor, lex, rules, static_offset,
};

pub(super) fn compare(comparison: Compare, order: Ordering) -> bool {
    match comparison {
        Compare::Eq => order.is_eq(),
        Compare::Ne => order.is_ne(),
        Compare::Lt => order.is_lt(),
        Compare::Le => order.is_le(),
        Compare::Gt => order.is_gt(),
        Compare::Ge => order.is_ge(),
    }
}

pub(super) fn trivial_requirement(predicate: &Predicate) -> Option<Finding> {
    let (NatKind::Number(left), NatKind::Number(right)) =
        (&predicate.left.kind, &predicate.right.kind)
    else {
        return None;
    };
    let (left, right) = (u32::try_from(*left).ok()?, u32::try_from(*right).ok()?);
    compare(predicate.comparison, left.cmp(&right)).then(|| {
        Finding::new(
            &rules::TRIVIAL_STATIC_REQUIREMENT,
            predicate.left.span.cover(predicate.right.span),
            rules::TRIVIAL_STATIC_REQUIREMENT.description,
        )
    })
}

pub(super) fn repacks(pattern: &Pattern, value: &Expr) -> bool {
    match (&pattern.kind, &value.kind) {
        (PatternKind::Name(name), ExprKind::Name(value)) => name.text == value.text,
        (PatternKind::Tuple(patterns), ExprKind::Tuple(values)) => {
            patterns.len() == values.len()
                && patterns
                    .iter()
                    .zip(values)
                    .all(|(pattern, value)| repacks(pattern, value))
        }
        _ => false,
    }
}

fn shifted_nat(natural: &Natural) -> Option<(&str, i64)> {
    if let NatKind::Sub(base, offset) = &natural.kind {
        let (NatKind::Name(base), NatKind::Number(offset)) = (&base.kind, &offset.kind) else {
            return None;
        };
        Some((base, -i64::from(u32::try_from(*offset).ok()?)))
    } else {
        static_offset(natural).map(|(base, offset)| (base, i64::from(offset)))
    }
}

fn literal_multiple(natural: &Natural) -> Option<(&str, u32)> {
    let NatKind::Mul(left, right) = &natural.kind else {
        return None;
    };
    let ((NatKind::Name(name), NatKind::Number(factor))
    | (NatKind::Number(factor), NatKind::Name(name))) = (&left.kind, &right.kind)
    else {
        return None;
    };
    let factor = u32::try_from(*factor).ok()?;
    (factor > 1).then_some((name, factor))
}

fn same_import_parent(left: &UseDecl, right: &UseDecl) -> bool {
    let (Some((_, left_path)), Some((_, right_path))) =
        (left.path.split_last(), right.path.split_last())
    else {
        return false;
    };
    left.public == right.public
        && !left_path.is_empty()
        && left_path
            .iter()
            .map(|part| &part.text)
            .eq(right_path.iter().map(|part| &part.text))
}

impl<'a> Visitor<'a> {
    pub(super) fn import_layout(&mut self, uses: &[UseDecl]) {
        // The parser flattens groups into leaves that share the original statement span.
        let single_imports = uses
            .chunk_by(|left, right| left.span == right.span)
            .map(|statement| {
                let [leaf] = statement else { return None };
                let text = &self.source[leaf.span.start..leaf.span.end];
                if text.contains('{')
                    && lex(text).is_ok_and(|tokens| {
                        tokens.iter().any(|token| token.kind == TokenKind::LBrace)
                    })
                {
                    self.findings.push(Finding::new(
                        &rules::SINGLE_MEMBER_IMPORT_GROUP,
                        leaf.span,
                        rules::SINGLE_MEMBER_IMPORT_GROUP.description,
                    ));
                    None
                } else {
                    Some(leaf)
                }
            })
            .collect::<Vec<_>>();
        for adjacent in single_imports.chunk_by(|left, right| match (left, right) {
            (Some(left), Some(right)) => {
                same_import_parent(left, right)
                    && self.source[left.span.end..right.span.start]
                        .chars()
                        .all(char::is_whitespace)
            }
            _ => false,
        }) {
            if let [Some(first), .., Some(last)] = adjacent {
                self.findings.push(Finding::new(
                    &rules::MERGE_ADJACENT_IMPORTS,
                    first.span.cover(last.span),
                    rules::MERGE_ADJACENT_IMPORTS.description,
                ));
            }
        }
    }

    // A local Bit and its polarity. Reject calls and multiple negations.
    fn bit_literal(&self, bit: BitExpr<'a>) -> Option<(&'a str, bool)> {
        match bit.negated() {
            Some(inner) => Some((self.local_bit_name(inner)?, false)),
            None => Some((self.local_bit_name(bit)?, true)),
        }
    }

    fn literal_pair(&self, [a, b]: [BitExpr<'a>; 2]) -> Option<[(&'a str, bool); 2]> {
        let pair = [self.bit_literal(a)?, self.bit_literal(b)?];
        (pair[0].0 != pair[1].0).then_some(pair)
    }

    fn product_literals(&self, bit: BitExpr<'a>) -> Option<[(&'a str, bool); 2]> {
        let (true, operands) = bit.binary()? else {
            return None;
        };
        self.literal_pair(operands)
    }

    pub(super) fn paired_parity(
        &self,
        span: Span,
        is_and: bool,
        left: BitExpr<'a>,
        right: BitExpr<'a>,
    ) -> Option<Finding> {
        // Put a parity on the right. Each side must read the same two
        // distinct locals, in either order, with at most one negation each.
        let (product, pair, parity) = match (left.binary()?, right.binary()?) {
            ((op, pair), (false, parity)) => (op, pair, parity),
            ((false, parity), (true, pair)) => (true, pair, parity),
            _ => return None,
        };
        let [(a, pa), (b, pb)] = self.literal_pair(pair)?;
        let [(c, pc), (d, pd)] = self.literal_pair(parity)?;
        if [a, b] != [c, d] && [a, b] != [d, c] {
            return None;
        }
        // Flipping both literals preserves parity. A product is true only
        // when both its literals are true, so their own parity is then zero.
        let opposite = (pa ^ pb) != (pc ^ pd);
        if !product {
            return opposite.then(|| {
                let result = if is_and { 0 } else { 1 };
                Finding::new(
                    &rules::BIT_OPPOSITE_PARITIES,
                    span,
                    format!(
                        "The parities of `{a}` and `{b}` are opposite, so the result is {result}."
                    ),
                )
            });
        }
        if is_and {
            let message = if opposite {
                "The parity is one whenever the product is one. The product alone gives the result."
            } else {
                "The parity is zero whenever the product is one. The result is always zero."
            };
            return Some(Finding::new(&rules::BIT_MASKED_PARITY, span, message));
        }
        // (u and v) xor (u xor v) is the inclusive disjunction.
        let complement = |name: &str, positive| {
            if positive {
                format!("not {name}")
            } else {
                name.to_owned()
            }
        };
        let neither = format!("{} and {}", complement(a, pa), complement(b, pb));
        let result = if opposite {
            neither
        } else {
            format!("not ({neither})")
        };
        Some(Finding::new(
            &rules::BIT_PRODUCT_XOR_PARITY,
            span,
            format!("The product and parity combine to `{result}`."),
        ))
    }

    pub(super) fn paired_masks(
        &self,
        span: Span,
        left: BitExpr<'a>,
        right: BitExpr<'a>,
    ) -> Option<Finding> {
        let (is_and, _) = left.binary()?;
        if is_and {
            let first = self.product_literals(left)?;
            let second = self.product_literals(right)?;
            for (name, positive) in first {
                if second.contains(&(name, !positive)) {
                    return Some(Finding::new(
                        &rules::BIT_CONFLICTING_PRODUCTS,
                        span,
                        format!(
                            "The masks require opposite values of `{name}`, so the result is zero."
                        ),
                    ));
                }
            }
            // Opposite tests take precedence. Identical pairs have their
            // own rule, so require three distinct local names here.
            let mut common = first.into_iter().filter(|literal| second.contains(literal));
            if let (Some((name, _)), None) = (common.next(), common.next()) {
                return Some(Finding::new(
                    &rules::BIT_OVERLAPPING_PRODUCTS,
                    span,
                    format!("Both products require the same value of `{name}`."),
                ));
            }
        }
        let [a, b] = self.local_bit_pair(left, is_and)?;
        let other = self.local_bit_pair(right, is_and)?;
        (other == [a, b] || other == [b, a]).then(|| {
            let op = if is_and { "and" } else { "xor" };
            Finding::new(
                &rules::BIT_REPEATED_PAIR,
                span,
                format!("Both masks compute `{a} {op} {b}`."),
            )
        })
    }

    fn nested_xor_complement(
        &self,
        span: Span,
        outer: BitExpr<'a>,
        nested: BitExpr<'a>,
    ) -> Option<Finding> {
        let (false, [a, b]) = nested.binary()? else {
            return None;
        };
        let (name, positive) = self.bit_literal(outer)?;
        for (candidate, remaining) in [(a, b), (b, a)] {
            if self.bit_literal(candidate) == Some((name, !positive)) {
                let other = self.local_bit_name(remaining)?;
                return (other != name).then(|| Finding::new(
                    &rules::BIT_XOR_NESTED_COMPLEMENT,
                    span,
                    format!("The opposite values of `{name}` make this parity equal to `not {other}`."),
                ));
            }
        }
        None
    }

    // Match two opposite assignments to exactly the same two local Bits.
    // Reordering the two products or the operands in either product is harmless.
    fn complementary_products(
        &self,
        span: Span,
        left: BitExpr<'a>,
        right: BitExpr<'a>,
    ) -> Option<Finding> {
        let [(x, positive_x), (y, positive_y)] = self.product_literals(left)?;
        let other = self.product_literals(right)?;
        if !other.contains(&(x, !positive_x)) || !other.contains(&(y, !positive_y)) {
            return None;
        }
        let (rule, result) = if positive_x == positive_y {
            (&rules::BIT_EQUALITY_PRODUCTS, format!("not ({x} xor {y})"))
        } else {
            (&rules::BIT_INEQUALITY_PRODUCTS, format!("{x} xor {y}"))
        };
        Some(Finding::new(
            rule,
            span,
            format!("These products compute `{result}`."),
        ))
    }

    pub(super) fn paired_bit_idiom(
        &self,
        span: Span,
        left: BitExpr<'a>,
        right: BitExpr<'a>,
    ) -> Option<Finding> {
        if let Some(finding) = self
            .nested_xor_complement(span, left, right)
            .or_else(|| self.nested_xor_complement(span, right, left))
            .or_else(|| self.complementary_products(span, left, right))
        {
            return Some(finding);
        }
        if let (Some(first), Some(second)) = (
            self.local_bit_pair(left, true),
            self.local_bit_pair(right, true),
        ) {
            let mut shared = first.into_iter().filter(|name| second.contains(name));
            let common = shared.next()?;
            return Some(if shared.next().is_some() {
                Finding::new(
                    &rules::BIT_DUPLICATE_CONJUNCTION,
                    span,
                    rules::BIT_DUPLICATE_CONJUNCTION.description,
                )
            } else {
                Finding::new(
                    &rules::BIT_FACTOR_COMMON_OPERAND,
                    span,
                    format!("Both conjunctions test the local Bit `{common}`."),
                )
            });
        }
        if let (Some(first), Some(second)) = (
            self.local_bit_pair(left, false),
            self.local_bit_pair(right, false),
        ) {
            let mut shared = first.into_iter().filter(|name| second.contains(name));
            let common = shared.next()?;
            let message = if shared.next().is_some() {
                "Both local Bits occur in both xor pairs, so the result is zero.".to_owned()
            } else {
                format!("The local Bit `{common}` cancels across these xor pairs.")
            };
            return Some(Finding::new(&rules::BIT_XOR_SHARED_OPERAND, span, message));
        }
        for (positive, negative) in [(left, right), (right, left)] {
            let (Some(pair), Some((true, [a, b]))) =
                (self.local_bit_pair(positive, true), negative.binary())
            else {
                continue;
            };
            for (value, negated) in [(a, b), (b, a)] {
                let (Some(when_false), Some(guard)) = (
                    self.local_bit_name(value),
                    negated.negated().and_then(|bit| self.local_bit_name(bit)),
                ) else {
                    continue;
                };
                if when_false == guard || !pair.contains(&guard) {
                    continue;
                }
                let when_true = pair.into_iter().find(|&name| name != guard)?;
                if when_false == when_true {
                    return Some(Finding::new(
                        &rules::BIT_COMPLEMENTED_CONJUNCTIONS,
                        span,
                        format!(
                            "The opposite tests of `{guard}` leave the shared Bit `{when_true}`."
                        ),
                    ));
                }
                return Some(Finding::new(
                    &rules::BIT_CONDITIONAL_SELECT,
                    span,
                    format!(
                        "The result is `{when_true}` when `{guard}` is one and `{when_false}` otherwise."
                    ),
                ));
            }
        }
        None
    }

    pub(super) fn bit_mask(
        &self,
        span: Span,
        condition: &str,
        first: BitExpr<'a>,
        second: BitExpr<'a>,
    ) -> Option<Finding> {
        for (kept, zero, guard) in [(first, second, ""), (second, first, "not ")] {
            let Some(value) = self.local_bit_name(kept).filter(|name| *name != condition) else {
                continue;
            };
            if zero.simple() == Some(SimpleResult::Bit(false)) {
                return Some(Finding::new(
                    &rules::IF_BIT_MASK,
                    span,
                    format!("This conditional computes ({guard}{condition}) and {value}."),
                ));
            }
        }
        None
    }

    pub(super) fn bit_or(
        &self,
        span: Span,
        condition: &str,
        first: BitExpr<'a>,
        second: BitExpr<'a>,
    ) -> Option<Finding> {
        for (one, other, guard) in [(first, second, ""), (second, first, "not ")] {
            if one.simple() != Some(SimpleResult::Bit(true)) {
                continue;
            }
            let value = self
                .local_bit_name(other)
                .filter(|name| *name != condition)?;
            return Some(Finding::new(
                &rules::IF_BIT_OR,
                span,
                format!(
                    "This conditional produces one when `{guard}{condition}` or `{value}` is one."
                ),
            ));
        }
        None
    }

    pub(super) fn reflexive_requirement(&self, predicate: &Predicate) -> Option<Finding> {
        let (NatKind::Name(left), NatKind::Name(right)) =
            (&predicate.left.kind, &predicate.right.kind)
        else {
            return None;
        };
        (self.same_static_name(left, right) && compare(predicate.comparison, Ordering::Equal)).then(
            || {
                Finding::new(
                    &rules::REFLEXIVE_STATIC_REQUIREMENT,
                    predicate.left.span.cover(predicate.right.span),
                    rules::REFLEXIVE_STATIC_REQUIREMENT.description,
                )
            },
        )
    }

    pub(super) fn scaled_comparison(&self, predicate: &Predicate) -> Option<Finding> {
        let (left, factor) = literal_multiple(&predicate.left)?;
        let (right, other_factor) = literal_multiple(&predicate.right)?;
        (factor == other_factor && self.same_static_name(left, left)
            && self.same_static_name(right, right)).then(|| Finding::new(
                &rules::SCALED_STATIC_COMPARISON,
                predicate.left.span.cover(predicate.right.span),
                format!("Both sides multiply by {factor}. This preserves the ordering of `{left}` and `{right}` when both products are defined."),
            ))
    }

    pub(super) fn static_arithmetic_pattern(&self, natural: &Natural) -> Option<Finding> {
        if let NatKind::Add(left, right) = &natural.kind {
            if let (Some((left, a)), Some((right, b))) =
                (literal_multiple(left), literal_multiple(right))
            {
                if self.same_static_name(left, right) {
                    let sum = a.checked_add(b)?;
                    return Some(Finding::new(
                        &rules::STATIC_FACTOR_COMMON_NAT,
                        natural.span,
                        format!("Both terms multiply `{left}`. Their coefficients sum to {sum}."),
                    ));
                }
            }
        }
        let (inner, offset) = match &natural.kind {
            NatKind::Add(left, right) => match (&left.kind, &right.kind) {
                (NatKind::Number(offset), _) => (right, i64::from(u32::try_from(*offset).ok()?)),
                (_, NatKind::Number(offset)) => (left, i64::from(u32::try_from(*offset).ok()?)),
                _ => return None,
            },
            NatKind::Sub(left, right) => {
                let NatKind::Number(offset) = right.kind else {
                    return None;
                };
                (left, -i64::from(u32::try_from(offset).ok()?))
            }
            _ => return None,
        };
        let (name, shift) = shifted_nat(inner)?;
        (offset != 0 && shift == -offset && self.same_static_name(name, name)).then(|| {
            Finding::new(
                &rules::STATIC_OFFSET_CANCELLATION,
                natural.span,
                format!("These offsets recover `{name}` when the intermediate value is defined."),
            )
        })
    }

    pub(super) fn shifted_comparison(&self, predicate: &Predicate) -> Option<Finding> {
        let order = match (&predicate.left.kind, &predicate.right.kind) {
            (NatKind::Name(name), _) => {
                let (base, shift) = shifted_nat(&predicate.right)?;
                self.same_static_name(name, base).then_some(0.cmp(&shift))?
            }
            (_, NatKind::Name(name)) => {
                let (base, shift) = shifted_nat(&predicate.left)?;
                self.same_static_name(name, base).then_some(shift.cmp(&0))?
            }
            _ => return None,
        };
        if order.is_eq() {
            return None;
        }
        let branch = if compare(predicate.comparison, order) {
            "first"
        } else {
            "second"
        };
        Some(Finding::new(
            &rules::STATIC_SHIFTED_COMPARISON,
            predicate.left.span.cover(predicate.right.span),
            format!(
                "When the shifted value is defined, this comparison selects the {branch} branch."
            ),
        ))
    }

    pub(super) fn extra_static_fold(
        &self,
        start: &Natural,
        end: &Natural,
        carry: &Pattern,
        body: &Block,
    ) -> Option<Finding> {
        let range = start.span.cover(end.span);
        match (&start.kind, &end.kind) {
            (NatKind::Name(left), NatKind::Name(right)) if self.same_static_name(left, right) => {
                Some(Finding::new(
                    &rules::SYMBOLIC_EMPTY_STATIC_FOLD,
                    range,
                    rules::SYMBOLIC_EMPTY_STATIC_FOLD.description,
                ))
            }
            (NatKind::Name(name), _)
                if shifted_nat(end).is_some_and(|(base, shift)| {
                    shift == 1 && self.same_static_name(name, base)
                }) =>
            {
                Some(Finding::new(
                    &rules::SYMBOLIC_SINGLE_ITERATION_STATIC_FOLD,
                    range,
                    "This fold executes once when its upper bound is defined.",
                ))
            }
            (_, NatKind::Name(name))
                if shifted_nat(start).is_some_and(|(base, shift)| {
                    shift == -1 && self.same_static_name(name, base)
                }) =>
            {
                Some(Finding::new(
                    &rules::SYMBOLIC_SINGLE_ITERATION_STATIC_FOLD,
                    range,
                    "This fold executes once when its lower bound is defined.",
                ))
            }
            (NatKind::Number(first), NatKind::Number(last))
                if 0 <= *first
                    && first < last
                    && *last <= i128::from(u32::MAX)
                    && body.statements.is_empty()
                    && !body.implicit_result
                    && matches!(carry.kind, PatternKind::Tuple(_))
                    && repacks(carry, &body.result) =>
            {
                Some(Finding::new(
                    &rules::UNCHANGED_STATIC_TUPLE_CARRY,
                    body.result.span,
                    rules::UNCHANGED_STATIC_TUPLE_CARRY.description,
                ))
            }
            _ => None,
        }
    }

    pub(super) fn bind_local(&mut self, pattern: &'a Pattern, value: &Expr) {
        let PatternKind::Name(name) = &pattern.kind else {
            self.pattern(pattern);
            return;
        };
        let literal = matches!(value.kind, ExprKind::Bit(_) | ExprKind::Unit);
        if literal
            && !name.text.starts_with('_')
            && self
                .active_binders
                .get(name.text.as_str())
                .is_some_and(BindingKind::is_value)
        {
            self.findings.push(Finding::new(
                &rules::SHADOWED_BY_LITERAL_BINDING,
                name.span,
                rules::SHADOWED_BY_LITERAL_BINDING.description,
            ));
        }
        let classical = matches!(
            value.kind,
            ExprKind::Not(_) | ExprKind::And(..) | ExprKind::Xor(..)
        ) || self.value_origin(value).is_some()
            || matches!(&value.kind, ExprKind::Name(value) if matches!(
                self.active_binders.get(value.text.as_str()), Some(BindingKind::ClassicalLocal(_))
            ));
        if classical {
            if !name.text.starts_with('_') {
                self.unused_locals.insert(name.span.start);
            }
            self.binder(name, BindingKind::ClassicalLocal(name.span.start));
        } else {
            self.binder(name, BindingKind::Value);
        }
    }

    pub(super) fn report_unused_local(&mut self, pattern: &Pattern) {
        if let PatternKind::Name(name) = &pattern.kind {
            if self.unused_locals.remove(&name.span.start) {
                self.findings.push(Finding::new(
                    &rules::UNUSED_CLASSICAL_LOCAL,
                    name.span,
                    rules::UNUSED_CLASSICAL_LOCAL.description,
                ));
            }
        }
    }

    fn primitive_call<'e>(&self, expression: &'e Expr, primitive: &str) -> Option<&'e [Expr]> {
        let ExprKind::Call {
            callee,
            static_args,
            args,
        } = &expression.kind
        else {
            return None;
        };
        (callee.text == primitive
            && static_args.is_empty()
            && self.bare_primitives.contains(primitive)
            && !self.active_binders.contains_key(primitive))
        .then_some(args)
    }

    pub(super) fn standard_function(&self, written: &str, module_name: &str, name: &str) -> bool {
        self.resolved
            && written.rsplit_once("::").map_or_else(
                || {
                    written == name
                        && self.bare_std_functions.contains(name)
                        && !self.active_binders.contains_key(name)
                },
                |(module, member)| module == module_name && member == name,
            )
    }

    fn standard_involution(&self, name: &str) -> Option<&'static str> {
        ["x", "z"]
            .into_iter()
            .find(|gate| self.standard_function(name, "std::gate", gate))
    }

    // Coefficients of pi/4 on |1>. Each of these gates fixes |0> exactly.
    fn standard_phase(&self, name: &str) -> Option<u32> {
        [("t", 1), ("s", 2), ("z", 4), ("sdg", 6), ("tdg", 7)]
            .into_iter()
            .find_map(|(gate, turns)| {
                self.standard_function(name, "std::gate", gate)
                    .then_some(turns)
            })
    }

    fn phase_name(turns: u32) -> Option<&'static str> {
        match turns % 8 {
            0 => Some("id"),
            1 => Some("t"),
            2 => Some("s"),
            4 => Some("z"),
            6 => Some("sdg"),
            7 => Some("tdg"),
            _ => None,
        }
    }

    pub(super) fn standard_adjoint(&self, operand: &StaticOp) -> Option<Finding> {
        let StaticOpKind::Name(name) = &operand.kind else {
            return None;
        };
        if self.standard_involution(self.resolved_name(name)).is_some() {
            return Some(Finding::new(
                &rules::ADJOINT_OF_STANDARD_INVOLUTION,
                operand.span,
                format!("The standard gate `{}` is its own adjoint.", name.text),
            ));
        }
        let inverse = Self::phase_name(8 - self.standard_phase(self.resolved_name(name))?)?;
        Some(Finding::new(
            &rules::ADJOINT_OF_STANDARD_PHASE,
            operand.span,
            format!("The adjoint of `{}` is `std::gate::{inverse}`.", name.text),
        ))
    }

    pub(super) fn standard_power(&self, name: &str, count: i128, span: Span) -> Option<Finding> {
        let count = u32::try_from(count).ok().filter(|count| *count > 1)?;
        if self.standard_involution(name).is_some() {
            let parity = if count % 2 == 0 {
                "An even number of applications gives the identity."
            } else {
                "An odd number of applications gives one application of the gate."
            };
            return Some(Finding::new(
                &rules::POWER_OF_STANDARD_INVOLUTION,
                span,
                format!("This power applies the standard gate `{name}` {count} times. {parity}"),
            ));
        }
        let gate = Self::phase_name(self.standard_phase(name)? * (count % 8))?;
        Some(Finding::new(
            &rules::POWER_OF_STANDARD_PHASE,
            span,
            format!("Applying `{name}` {count} times gives `std::gate::{gate}`."),
        ))
    }

    fn unary_call<'b, 'c>(&'c self, expression: &'b Expr) -> Option<(&'c str, &'b Expr)>
    where
        'b: 'c,
    {
        let ExprKind::Call {
            callee,
            static_args,
            args,
        } = &expression.kind
        else {
            return None;
        };
        let ([], [input]) = (static_args.as_slice(), args.as_slice()) else {
            return None;
        };
        Some((self.resolved_name(callee), input))
    }

    // Match only unary calls resolved in the current scope. Primitive H is
    // not a bundled name and cannot participate in the static X/Z rules.
    fn involution_call(&self, name: &str) -> Option<&'static str> {
        if name == "h"
            && self.bare_primitives.contains("h")
            && !self.active_binders.contains_key("h")
        {
            Some("h")
        } else {
            self.standard_involution(name)
        }
    }

    fn repeated_involution(
        &self,
        gate: &str,
        mut rest: &Expr,
        parent: Option<&str>,
        span: Span,
    ) -> Option<Finding> {
        if parent.and_then(|name| self.involution_call(name)) == Some(gate) {
            return None;
        }
        let mut count = 2;
        while let Some((name, next)) = self.unary_call(rest) {
            if self.involution_call(name) != Some(gate) {
                break;
            }
            count += 1;
            rest = next;
        }
        let (rule, label) = match gate {
            "h" => (&rules::REPEATED_HADAMARD, "Hadamard"),
            "x" => (&rules::REPEATED_STANDARD_INVOLUTION, "standard X"),
            _ => (&rules::REPEATED_STANDARD_INVOLUTION, "standard Z"),
        };
        let result = if count % 2 == 0 {
            "the identity".to_owned()
        } else {
            format!("one {label} gate")
        };
        Some(
            Finding::new(
                rule,
                span,
                format!("These {count} {label} applications give {result}."),
            )
            .before(rest),
        )
    }

    fn phase_scalar(turns: u32) -> Option<&'static str> {
        match turns {
            1 => Some("exp(iπ/4)"),
            2 => Some("i"),
            4 => Some("-1"),
            6 => Some("-i"),
            7 => Some("exp(-iπ/4)"),
            _ => None,
        }
    }

    fn phase_around_x(
        &self,
        outer: &str,
        inner: &str,
        argument: &Expr,
        span: Span,
    ) -> Option<Finding> {
        let (third, rest) = self.unary_call(argument)?;
        // For D = diag(1, w), X D X = w D† and D X D = w X.
        let (rule, turns, gate) = if self.standard_function(outer, "std::gate", "x")
            && self.standard_function(third, "std::gate", "x")
        {
            let turns = self.standard_phase(inner)?;
            (
                &rules::X_CONJUGATED_PHASE,
                turns,
                Self::phase_name(8 - turns)?,
            )
        } else {
            let turns = self.standard_phase(outer)?;
            if !self.standard_function(inner, "std::gate", "x")
                || self.standard_phase(third) != Some(turns)
            {
                return None;
            }
            (&rules::PHASE_SANDWICH, turns, "x")
        };
        let scalar = Self::phase_scalar(turns)?;
        Some(
            Finding::new(
                rule,
                span,
                format!(
                    "This sequence equals `std::gate::{gate}` multiplied by the scalar {scalar}."
                ),
            )
            .before(rest),
        )
    }

    fn phase_replacement(turns: u32) -> Option<String> {
        Some(match turns % 8 {
            3 => "`std::gate::s` followed by `std::gate::t`".to_owned(),
            5 => "`std::gate::sdg` followed by `std::gate::tdg`".to_owned(),
            _ => format!("`std::gate::{}`", Self::phase_name(turns)?),
        })
    }

    pub(super) fn mixed_phases(&self, expression: &Expr, parent: Option<&str>) -> Option<Finding> {
        if parent.and_then(|name| self.standard_phase(name)).is_some() {
            return None;
        }
        let (outer, mut rest) = self.unary_call(expression)?;
        let first = self.standard_phase(outer)?;
        let mut turns = first;
        let mut last = first;
        let mut count = 1;
        let mut repeated = true;
        let mut alternating = true;
        let mut inner = outer;
        while let Some((name, next)) = self.unary_call(rest) {
            let Some(phase) = self.standard_phase(name) else {
                break;
            };
            repeated &= phase == first;
            alternating &= phase + last == 8;
            turns = (turns + phase) % 8;
            count += 1;
            last = phase;
            inner = name;
            rest = next;
        }
        if repeated || alternating || (count == 2 && matches!(turns, 3 | 5)) {
            return None;
        }
        let replacement = Self::phase_replacement(turns)?;
        let gates = if count == 2 {
            format!("The phase gates `{inner}` and `{outer}`")
        } else {
            format!("These {count} phase gates")
        };
        Some(
            Finding::new(
                &rules::MIXED_STANDARD_PHASES,
                expression.span,
                format!("{gates} combine to {replacement}."),
            )
            .before(rest),
        )
    }

    pub(super) fn nested_gates(&self, expression: &Expr, parent: Option<&str>) -> Option<Finding> {
        let (outer, input) = self.unary_call(expression)?;
        let span = expression.span;
        if self.standard_phase(outer).is_some() && self.fresh_bit(input) {
            return Some(Finding::new(
                &rules::PHASE_ON_FRESH_ZERO,
                span,
                format!("The phase gate `{outer}` leaves this fresh zero unchanged."),
            ));
        }
        let (inner, argument) = self.unary_call(input)?;
        if self.standard_function(inner, "std::gate", "x") && self.fresh_bit(argument) {
            if let Some(turns) = self.standard_phase(outer) {
                let scalar = Self::phase_scalar(turns)?;
                return Some(Finding::new(
                    &rules::PHASE_ON_FRESH_ONE,
                    span,
                    format!(
                        "The phase gate `{outer}` multiplies this fresh one by the scalar {scalar}."
                    ),
                ));
            }
        }
        if let Some(gate) = self.involution_call(outer) {
            if self.involution_call(inner) == Some(gate) {
                return self.repeated_involution(gate, argument, parent, span);
            }
            if gate == "h" {
                let conjugate = match self.standard_involution(inner)? {
                    "x" => "z",
                    _ => "x",
                };
                let [rest] = self.primitive_call(argument, "h")? else {
                    return None;
                };
                return Some(
                    Finding::new(
                        &rules::HADAMARD_CONJUGATION,
                        span,
                        format!(
                            "Conjugating `{inner}` by Hadamards gives `std::gate::{conjugate}`."
                        ),
                    )
                    .before(rest),
                );
            }
            if self.involution_call(inner) == Some("h") {
                if gate == "x" && self.fresh_bit(argument) {
                    return Some(Finding::new(
                        &rules::X_ON_FRESH_PLUS,
                        span,
                        rules::X_ON_FRESH_PLUS.description,
                    ));
                }
                let (other, rest) = self.unary_call(argument)?;
                if self.standard_involution(other)? != gate {
                    return Some(
                        Finding::new(
                            &rules::HADAMARD_BETWEEN_PAULIS,
                            span,
                            "These X and Z gates leave the intervening Hadamard unchanged, including its phase.",
                        )
                        .before(rest),
                    );
                }
            }
        }
        if let Some(finding) = self.phase_around_x(outer, inner, argument, span) {
            return Some(finding);
        }
        let a = self.standard_phase(outer)?;
        let b = self.standard_phase(inner)?;
        let inverse = a + b == 8;
        if !inverse && a != b {
            return None;
        }
        let follows = |prev, phase| {
            if inverse {
                prev + phase == 8
            } else {
                prev == phase
            }
        };
        if parent
            .and_then(|name| self.standard_phase(name))
            .is_some_and(|p| follows(p, a))
        {
            return None;
        }
        let mut count = 2;
        let mut last = b;
        let mut rest = argument;
        while let Some((name, next)) = self.unary_call(rest) {
            let Some(phase) = self.standard_phase(name) else {
                break;
            };
            if !follows(last, phase) {
                break;
            }
            last = phase;
            count += 1;
            rest = next;
        }
        let (rule, message) = if inverse {
            let message = if count == 2 {
                format!("The phase gates `{inner}` and `{outer}` cancel exactly.")
            } else {
                let result = Self::phase_replacement(a * (count % 2))?;
                format!("These {count} alternating phase gates give {result}.")
            };
            (&rules::INVERSE_STANDARD_PHASES, message)
        } else {
            let result = Self::phase_replacement(a * (count % 8))?;
            (
                &rules::REPEATED_STANDARD_PHASE,
                format!("These {count} applications of `{outer}` give {result}."),
            )
        };
        Some(Finding::new(rule, span, message).before(rest))
    }

    fn fresh_bit(&self, expression: &Expr) -> bool {
        matches!(&expression.kind, ExprKind::Call { callee, static_args, args }
            if static_args.is_empty() && args.is_empty()
                && self.standard_function(self.resolved_name(callee), "std::state", "init0"))
    }

    fn is_reset(&self, name: &str) -> bool {
        self.standard_function(name, "std::state", "reset")
    }

    // Only the unconditional primitive and its direct adjoint have this
    // syntactic form. Never look through a control or a user operation.
    fn scalar_phase(&self, input: &Expr) -> bool {
        const NAME: &str = "global_phase_eighth";
        match &input.kind {
            ExprKind::Adjoint { operation, .. } => {
                matches!(&operation.kind, StaticOpKind::Name(name) if name.text == NAME)
                    && self.bare_primitives.contains(NAME)
                    && !self.active_binders.contains_key(NAME)
            }
            _ => matches!(self.primitive_call(input, NAME), Some([_])),
        }
    }

    pub(super) fn observation_pattern(
        &self,
        expression: &Expr,
        parent: Option<&str>,
    ) -> Option<Finding> {
        let (outer, input) = self.unary_call(expression)?;
        let reset = self.is_reset(outer);
        let consumes = matches!(outer, "measure_z" | "discard")
            && self.primitive_call(expression, outer).is_some();
        if !reset && !consumes {
            return None;
        }
        let report = |rule: &'static rules::Rule| {
            Some(Finding::new(rule, expression.span, rule.description))
        };
        if self.scalar_phase(input) {
            return report(&rules::SCALAR_BEFORE_OBSERVATION);
        }
        if reset && self.fresh_bit(input) {
            return report(&rules::RESET_ON_FRESH_ZERO);
        }
        let (inner, arg) = self.unary_call(input)?;
        if self.is_reset(inner) {
            return match outer {
                "discard" => report(&rules::DISCARD_AFTER_RESET),
                "measure_z" => report(&rules::MEASURE_AFTER_RESET),
                _ if parent.is_some_and(|name| self.is_reset(name)) => None,
                _ => report(&rules::REPEATED_RESET),
            };
        }
        if reset && (self.involution_call(inner).is_some() || self.standard_phase(inner).is_some())
        {
            return report(&rules::GATE_BEFORE_RESET);
        }
        if outer != "measure_z" || self.involution_call(inner) != Some("h") {
            return None;
        }
        let (phase, state) = self.unary_call(arg)?;
        // H Sdg reads +Y, H S reads -Y. Both X and Z exchange the two
        // outcomes in either convention. Preserve the original phase gate.
        if !matches!(self.standard_phase(phase), Some(2 | 6)) {
            return None;
        }
        let (pauli, rest) = self.unary_call(state)?;
        let gate = self.standard_involution(pauli)?;
        Some(
            Finding::new(
                &rules::PAULI_BEFORE_Y_MEASUREMENT,
                expression.span,
                format!("The `{gate}` gate exchanges this Y-basis measurement's labels."),
            )
            .before(rest),
        )
    }

    pub(super) fn resource_pattern(&self, expression: &Expr) -> Option<Finding> {
        let ExprKind::Call { callee, .. } = &expression.kind else {
            return None;
        };
        let [arg] = self.primitive_call(expression, &callee.text)? else {
            return None;
        };
        let (rule, message) = match callee.text.as_str() {
            "split" if matches!(self.primitive_call(arg, "join"), Some([_, _])) => (
                &rules::SPLIT_JOIN_ROUND_TRIP,
                rules::SPLIT_JOIN_ROUND_TRIP.description,
            ),
            "finish"
                if matches!(self.primitive_call(arg, "unit"), Some([value])
                if matches!(value.kind, ExprKind::Unit)) =>
            {
                (
                    &rules::FINISH_UNIT_ROUND_TRIP,
                    rules::FINISH_UNIT_ROUND_TRIP.description,
                )
            }
            "discard"
                if self.unary_call(arg).is_some_and(|(name, _)| {
                    self.involution_call(name).is_some() || self.standard_phase(name).is_some()
                }) =>
            {
                (
                    &rules::GATE_BEFORE_DISCARD,
                    rules::GATE_BEFORE_DISCARD.description,
                )
            }
            "measure_z" if self.fresh_bit(arg) => (
                &rules::FRESH_BIT_IMMEDIATELY_CONSUMED,
                "This measurement immediately consumes a fresh standard Bit.",
            ),
            "measure_z" => {
                let (gate, input) = self.unary_call(arg)?;
                if self.standard_phase(gate).is_some() {
                    (
                        &rules::PHASE_BEFORE_Z_MEASUREMENT,
                        rules::PHASE_BEFORE_Z_MEASUREMENT.description,
                    )
                } else if self.standard_function(gate, "std::gate", "x") {
                    (
                        &rules::X_BEFORE_Z_MEASUREMENT,
                        rules::X_BEFORE_Z_MEASUREMENT.description,
                    )
                } else if self.involution_call(gate) == Some("h") {
                    let (name, _) = self.unary_call(input)?;
                    match self.standard_involution(name)? {
                        "x" => (
                            &rules::X_BEFORE_X_MEASUREMENT,
                            "X leaves this X-basis readout unchanged.",
                        ),
                        "z" => (
                            &rules::Z_BEFORE_X_MEASUREMENT,
                            "Z complements this X-basis readout.",
                        ),
                        _ => return None,
                    }
                } else {
                    return None;
                }
            }
            "discard" if self.fresh_bit(arg) => (
                &rules::FRESH_BIT_IMMEDIATELY_CONSUMED,
                "This discard immediately consumes a fresh standard Bit.",
            ),
            _ => return None,
        };
        Some(Finding::new(rule, expression.span, message))
    }
}
