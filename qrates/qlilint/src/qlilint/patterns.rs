//! Narrow patterns over the syntax accepted by the ordinary checker.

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

    pub(super) fn paired_bit_idiom(
        &self,
        span: Span,
        left: BitExpr<'a>,
        right: BitExpr<'a>,
    ) -> Option<Finding> {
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
        written.rsplit_once("::").map_or_else(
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

    pub(super) fn involution_operand(&self, operand: &StaticOp) -> Option<Finding> {
        let StaticOpKind::Name(name) = &operand.kind else {
            return None;
        };
        self.standard_involution(&name.text).map(|_| {
            Finding::new(
                &rules::ADJOINT_OF_STANDARD_INVOLUTION,
                operand.span,
                format!("The standard gate `{}` is its own adjoint.", name.text),
            )
        })
    }

    pub(super) fn power_of_involution(
        &self,
        name: &str,
        count: i128,
        span: Span,
    ) -> Option<Finding> {
        let count = u32::try_from(count).ok().filter(|count| *count > 1)?;
        self.standard_involution(name).map(|_| {
            let parity = if count % 2 == 0 {
                "An even number of applications gives the identity."
            } else {
                "An odd number of applications gives one application of the gate."
            };
            Finding::new(
                &rules::POWER_OF_STANDARD_INVOLUTION,
                span,
                format!("This power applies the standard gate `{name}` {count} times. {parity}"),
            )
        })
    }

    pub(super) fn repeated_standard_involution(
        &self,
        span: Span,
        callee: &str,
        static_args: &[StaticOp],
        args: &[Expr],
    ) -> Option<Finding> {
        let ([], [inner]) = (static_args, args) else {
            return None;
        };
        let ExprKind::Call {
            callee: inner_callee,
            static_args: inner_static,
            args: inner_args,
        } = &inner.kind
        else {
            return None;
        };
        let gate = self.standard_involution(callee)?;
        (inner_static.is_empty()
            && inner_args.len() == 1
            && self.standard_involution(&inner_callee.text) == Some(gate))
        .then(|| {
            Finding::new(
                &rules::REPEATED_STANDARD_INVOLUTION,
                span,
                format!("These nested applications of standard `{gate}` give the identity."),
            )
        })
    }

    fn fresh_bit(&self, expression: &Expr) -> bool {
        matches!(&expression.kind, ExprKind::Call { callee, static_args, args }
            if static_args.is_empty() && args.is_empty()
                && self.standard_function(&callee.text, "std::state", "init0"))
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
            "measure_z" if self.fresh_bit(arg) => (
                &rules::FRESH_BIT_IMMEDIATELY_CONSUMED,
                "This measurement immediately consumes a fresh standard Bit.",
            ),
            "discard" if self.fresh_bit(arg) => (
                &rules::FRESH_BIT_IMMEDIATELY_CONSUMED,
                "This discard immediately consumes a fresh standard Bit.",
            ),
            _ => return None,
        };
        Some(Finding::new(rule, expression.span, message))
    }
}
