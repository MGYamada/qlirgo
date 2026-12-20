//! The final two segments of a variant name are its type and label.
//! Collect these positions from the ordinary parser before interning modules.
//! A lexical prefix can also name a module in the same source tree.
// Copyright 2026 Qleisli Project Contributors. SPDX-License-Identifier: Apache-2.0.

use super::super::frontend::ast::{
    BasisExpr, BasisExprKind, Block, CoherentArm, Expr, ExprKind, FnBody, Module, QuantumLabel,
    StmtKind,
};
use std::collections::BTreeSet;

enum Node<'a> {
    Body(&'a Block),
    Value(&'a Expr),
    Basis(&'a BasisExpr),
    Arm(&'a CoherentArm),
}

/// Byte offsets of the first identifier, including the direct alias for
/// external paths. Use a work list for nested matches and long expressions.
pub(super) fn starts(module: &Module) -> BTreeSet<usize> {
    use Node::*;
    let mut positions = BTreeSet::new();
    let mut pending = Vec::new();
    for decl in &module.decls {
        match &decl.body {
            FnBody::Basis(expr) => pending.push(Basis(expr)),
            FnBody::Quantum(block) => pending.push(Body(block)),
            FnBody::Natural(_)
            | FnBody::Meaning { .. }
            | FnBody::MeaningReference { .. }
            | FnBody::MeaningCompose { .. }
            | FnBody::MeaningTensor { .. } => {}
        }
    }
    while let Some(node) = pending.pop() {
        match node {
            Body(block) => {
                pending.push(Value(&block.result));
                for stmt in &block.statements {
                    match &stmt.kind {
                        StmtKind::Let { value, .. }
                        | StmtKind::MutableLet { value, .. }
                        | StmtKind::Assign { value, .. }
                        | StmtKind::Expr(value) => pending.push(Value(value)),
                        StmtKind::StaticLet { .. } => {}
                    }
                }
            }
            Arm(CoherentArm::Block(block)) => pending.push(Body(block)),
            Arm(CoherentArm::Operation(_)) => {}
            Value(expr) => match &expr.kind {
                ExprKind::Variant(v) => {
                    positions.insert(v.type_name.span.start);
                }
                ExprKind::Match(m) => {
                    pending.push(Value(&m.scrutinee));
                    for arm in &m.arms {
                        positions.insert(arm.label.type_name.span.start);
                        pending.push(Body(&arm.body));
                    }
                }
                ExprKind::QuantumMatch(m) => {
                    pending.extend([Value(&m.selector), Value(&m.target)]);
                    for arm in &m.arms {
                        if let QuantumLabel::Variant(v) = &arm.label {
                            positions.insert(v.type_name.span.start);
                        }
                        pending.push(Arm(&arm.body));
                    }
                }
                ExprKind::Record(r) => pending.extend(r.fields.iter().map(|f| Value(&f.value))),
                ExprKind::Field { receiver, .. } | ExprKind::Not(receiver) => {
                    pending.push(Value(receiver))
                }
                ExprKind::UnsupportedClosure(c) => pending.push(Body(&c.body)),
                ExprKind::Workspace(w) => {
                    pending.extend([Value(&w.data), Body(&w.body)]);
                    pending.extend(w.dirty.iter().map(Value));
                }
                ExprKind::AccessCall { args, .. } => {
                    pending.extend(args.iter().map(|a| Value(&a.value)))
                }
                ExprKind::ApplyStatic { input, .. }
                | ExprKind::ApplyContract { input, .. }
                | ExprKind::Adjoint { input, .. }
                | ExprKind::RepeatStatic { input, .. } => pending.push(Value(input)),
                ExprKind::QuantumIf {
                    control,
                    target,
                    zero,
                    one,
                } => {
                    pending.extend([Value(control), Value(target), Arm(zero), Arm(one)]);
                }
                ExprKind::Controlled { args, .. }
                | ExprKind::Call { args, .. }
                | ExprKind::Tuple(args) => pending.extend(args.iter().map(Value)),
                ExprKind::If {
                    condition,
                    then_branch,
                    else_branch,
                } => {
                    pending.extend([Value(condition), Body(then_branch), Body(else_branch)]);
                }
                ExprKind::StaticIf {
                    then_branch,
                    else_branch,
                    ..
                } => {
                    pending.extend([Body(then_branch), Body(else_branch)]);
                }
                ExprKind::StaticFold {
                    initial: source,
                    body,
                    ..
                }
                | ExprKind::WithComputed { source, body, .. }
                | ExprKind::CertifiedComputed { source, body, .. } => {
                    pending.extend([Value(source), Body(body)]);
                }
                ExprKind::And(a, b) | ExprKind::Xor(a, b) => pending.extend([Value(a), Value(b)]),
                ExprKind::CoherentLift { input, basis, .. } => {
                    pending.extend([Value(input), Basis(basis)])
                }
                ExprKind::Name(_) | ExprKind::Bit(_) | ExprKind::Unit => {}
            },
            Basis(expr) => match &expr.kind {
                BasisExprKind::Variant(v) => {
                    positions.insert(v.type_name.span.start);
                }
                BasisExprKind::Match(m) => {
                    pending.push(Basis(&m.scrutinee));
                    for arm in &m.arms {
                        positions.insert(arm.label.type_name.span.start);
                        pending.push(Basis(&arm.body));
                    }
                }
                BasisExprKind::Record(r) => {
                    pending.extend(r.fields.iter().map(|f| Basis(&f.value)))
                }
                BasisExprKind::Field { receiver, .. }
                | BasisExprKind::BitIndex { receiver, .. }
                | BasisExprKind::Not(receiver) => pending.push(Basis(receiver)),
                BasisExprKind::Call { args, .. } | BasisExprKind::Tuple(args) => {
                    pending.extend(args.iter().map(Basis))
                }
                BasisExprKind::And(a, b) | BasisExprKind::Xor(a, b) => {
                    pending.extend([Basis(a), Basis(b)])
                }
                BasisExprKind::Name(_) | BasisExprKind::Bit(_) | BasisExprKind::Unit => {}
            },
        }
    }
    positions
}
