//! Select module owners from the linked syntax before charging loader budgets.
//! Only the checker resolves visibility, imported names and reexports.

use std::collections::BTreeSet;

use qleisli::frontend::ast::{
    AxisSelection, BasisExpr, BasisExprKind, Block, CoherentArm, Count, Expr, ExprKind, FnBody,
    Ident, NatKind, Natural, Predicate, QuantumLabel, Requirement, StaticOp, StaticOpKind,
    StaticParamKind, StmtKind, Type, TypeDeclKind, TypeKind,
};
use qleisli::frontend::parser::parse_module;

pub(super) fn referenced_modules(source: &str) -> BTreeSet<String> {
    let Ok(syntax) = parse_module(source) else {
        // Leave the original parse diagnostic to the linked loader.
        return BTreeSet::new();
    };
    let mut owners = Owners::default();
    for import in &syntax.uses {
        if let Some((_, prefix)) = import.path.split_last() {
            owners.modules.insert(
                prefix
                    .iter()
                    .map(|part| part.text.as_str())
                    .collect::<Vec<_>>()
                    .join("::"),
            );
        }
    }
    for declaration in &syntax.type_decls {
        if let TypeDeclKind::Record { fields } = &declaration.kind {
            for field in fields {
                owners.ty(&field.ty);
            }
        }
    }
    for declaration in &syntax.decls {
        for parameter in &declaration.static_params {
            if let StaticParamKind::Operation {
                basis,
                codomain,
                meaning,
            } = &parameter.kind
            {
                owners.ty(basis);
                if let Some(ty) = codomain {
                    owners.ty(ty);
                }
                if let Some(name) = meaning {
                    owners.name(name);
                }
            }
        }
        for requirement in &declaration.requires {
            match requirement {
                Requirement::Access(access) => owners.name(&access.name),
                Requirement::Predicate(predicate) => owners.predicate(predicate),
            }
        }
        for parameter in &declaration.params {
            owners.ty(&parameter.ty);
        }
        if let Some(ty) = &declaration.meaning_domain {
            owners.ty(ty);
        }
        owners.ty(&declaration.return_type);
        match &declaration.body {
            FnBody::Natural(n) => owners.natural(n),
            FnBody::Meaning { function, .. } | FnBody::MeaningReference { function } => {
                owners.name(function)
            }
            FnBody::MeaningCompose { first, second }
            | FnBody::MeaningTensor {
                left: first,
                right: second,
            } => {
                owners.name(first);
                owners.name(second);
            }
            FnBody::Basis(body) => owners.basis(body),
            FnBody::Quantum(body) => owners.block(body),
        }
    }
    owners.modules
}

// The linked compiler may stop in a bundled module without providing a
// source span for the caller. Show a bounded sample of actual entry calls.
// This is syntax context, not a reconstructed expansion stack.
pub(super) fn entry_calls(body: &FnBody) -> Vec<(String, usize)> {
    let mut owners = Owners {
        calls: Some(Vec::new()),
        ..Owners::default()
    };
    if let FnBody::Quantum(block) = body {
        owners.block(block);
    }
    owners.calls.unwrap_or_default()
}

#[derive(Default)]
struct Owners {
    modules: BTreeSet<String>,
    calls: Option<Vec<(String, usize)>>,
}

impl Owners {
    // The parser splits a variant into a type identifier and a member.
    // References to the type use exactly the same rule as function names.
    fn name(&mut self, ident: &Ident) {
        if let Some((module, _)) = ident.text.rsplit_once("::") {
            self.modules.insert(module.to_owned());
        }
    }

    fn ty(&mut self, ty: &Type) {
        match &ty.kind {
            TypeKind::Unit | TypeKind::Bit => {}
            TypeKind::Bits(n) => self.natural(n),
            TypeKind::Named(name) => self.name(name),
            TypeKind::Q(inner) => self.ty(inner),
            TypeKind::Tuple(items) => items.iter().for_each(|item| self.ty(item)),
        }
    }

    fn natural(&mut self, n: &Natural) {
        match &n.kind {
            NatKind::Number(_) | NatKind::Name(_) => {}
            NatKind::Call { callee, arguments } => {
                self.name(callee);
                for arg in arguments {
                    self.natural(arg);
                }
            }
            NatKind::Add(a, b) | NatKind::Sub(a, b) | NatKind::Mul(a, b) => {
                self.natural(a);
                self.natural(b);
            }
        }
    }

    fn predicate(&mut self, predicate: &Predicate) {
        self.natural(&predicate.left);
        self.natural(&predicate.right);
    }

    fn operation(&mut self, op: &StaticOp) {
        use StaticOpKind::*;
        match &op.kind {
            Name(name) => self.name(name),
            Type(ty) => self.ty(ty),
            Natural(n) => self.natural(n),
            Bind {
                implementation,
                meaning,
            } => {
                self.name(implementation);
                self.name(meaning);
            }
            Inverse(inner) | Controlled(inner) => self.operation(inner),
            Then(a, b) | Tensor(a, b) | Conjugate(a, b) => {
                self.operation(a);
                self.operation(b);
            }
            Repeat(Count::Natural(n) | Count::Power(n), inner) => {
                self.natural(n);
                self.operation(inner);
            }
            Specialize { name, arguments } => self.callee(name, arguments),
        }
    }

    fn callee(&mut self, name: &Ident, arguments: &[StaticOp]) {
        self.name(name);
        if let Some(calls) = &mut self.calls {
            if calls.len() < 4 && !calls.iter().any(|(text, _)| text == &name.text) {
                calls.push((name.text.clone(), name.span.start));
            }
        }
        for argument in arguments {
            self.operation(argument);
        }
    }

    fn basis(&mut self, expr: &BasisExpr) {
        use BasisExprKind::*;
        match &expr.kind {
            Bit(_) | Unit => {}
            Name(name) => self.name(name),
            Variant(value) => self.name(&value.type_name),
            Record(value) => {
                self.name(&value.type_name);
                for field in &value.fields {
                    self.basis(&field.value);
                }
            }
            Match(selection) => {
                self.basis(&selection.scrutinee);
                for arm in &selection.arms {
                    self.name(&arm.label.type_name);
                    self.basis(&arm.body);
                }
            }
            Field { receiver, .. } | BitIndex { receiver, .. } | Not(receiver) => {
                self.basis(receiver)
            }
            Tuple(items) => items.iter().for_each(|item| self.basis(item)),
            Call { callee, args } => {
                self.name(callee);
                for arg in args {
                    self.basis(arg);
                }
            }
            And(a, b) | Xor(a, b) => {
                self.basis(a);
                self.basis(b);
            }
        }
    }

    fn block(&mut self, block: &Block) {
        for stmt in &block.statements {
            match &stmt.kind {
                StmtKind::StaticLet { value, .. } => self.natural(value),
                StmtKind::Let { value, .. }
                | StmtKind::MutableLet { value, .. }
                | StmtKind::Assign { value, .. }
                | StmtKind::Expr(value) => self.expr(value),
            }
        }
        self.expr(&block.result);
    }

    fn arm(&mut self, arm: &CoherentArm) {
        match arm {
            CoherentArm::Operation(op) => self.operation(op),
            CoherentArm::Block(body) => self.block(body),
        }
    }

    fn expr(&mut self, expr: &Expr) {
        use ExprKind::*;
        match &expr.kind {
            Bit(_) | Unit => {}
            Name(name) => self.name(name),
            Variant(value) => self.name(&value.type_name),
            Record(value) => {
                self.name(&value.type_name);
                for field in &value.fields {
                    self.expr(&field.value);
                }
            }
            Match(selection) => {
                self.expr(&selection.scrutinee);
                for arm in &selection.arms {
                    self.name(&arm.label.type_name);
                    self.block(&arm.body);
                }
            }
            Field { receiver, .. } | Not(receiver) => self.expr(receiver),
            UnsupportedClosure(closure) => self.block(&closure.body),
            Workspace(scope) => {
                self.expr(&scope.data);
                if let Some(dirty) = &scope.dirty {
                    self.expr(dirty);
                }
                self.name(&scope.logical);
                self.block(&scope.body);
            }
            Tuple(items) => items.iter().for_each(|item| self.expr(item)),
            And(a, b) | Xor(a, b) => {
                self.expr(a);
                self.expr(b);
            }
            AccessCall {
                callee,
                static_args,
                args,
            } => {
                self.callee(callee, static_args);
                for arg in args {
                    self.expr(&arg.value);
                    match arg.selection() {
                        Some(AxisSelection::Index(n)) => self.natural(n),
                        Some(AxisSelection::Range { start, end }) => {
                            self.natural(start);
                            self.natural(end);
                        }
                        None => {}
                    }
                }
            }
            Call {
                callee,
                static_args,
                args,
            } => {
                self.callee(callee, static_args);
                for arg in args {
                    self.expr(arg);
                }
            }
            ApplyStatic { operation, input } | Adjoint { operation, input } => {
                self.operation(operation);
                self.expr(input);
            }
            ApplyContract {
                implementation,
                specification,
                input,
            } => {
                self.name(implementation);
                self.name(specification);
                self.expr(input);
            }
            RepeatStatic {
                function, input, ..
            } => {
                self.name(function);
                self.expr(input);
            }
            QuantumMatch(selection) => {
                self.expr(&selection.selector);
                self.expr(&selection.target);
                for arm in &selection.arms {
                    if let QuantumLabel::Variant(value) = &arm.label {
                        self.name(&value.type_name);
                    }
                    self.arm(&arm.body);
                }
            }
            QuantumIf {
                control,
                target,
                zero,
                one,
            } => {
                self.expr(control);
                self.expr(target);
                self.arm(zero);
                self.arm(one);
            }
            Controlled { operation, args } => {
                self.operation(operation);
                for arg in args {
                    self.expr(arg);
                }
            }
            StaticIf {
                predicate,
                then_branch,
                else_branch,
            } => {
                self.predicate(predicate);
                self.block(then_branch);
                self.block(else_branch);
            }
            If {
                condition,
                then_branch,
                else_branch,
            } => {
                self.expr(condition);
                self.block(then_branch);
                self.block(else_branch);
            }
            StaticFold {
                start,
                end,
                initial,
                body,
                ..
            } => {
                self.natural(start);
                self.natural(end);
                self.expr(initial);
                self.block(body);
            }
            CoherentLift { input, basis, .. } => {
                self.expr(input);
                self.basis(basis);
            }
            WithComputed {
                source,
                function,
                static_args,
                body,
                ..
            }
            | CertifiedComputed {
                source,
                function,
                static_args,
                body,
                ..
            } => {
                if let CertifiedComputed { logical, .. } = &expr.kind {
                    self.name(logical);
                }
                self.expr(source);
                self.callee(function, static_args);
                self.block(body);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owners_follow_the_parsed_role_of_each_path() {
        for (source, expected) in [
            ("pub use api::inner::{Choice, select};", "api::inner"),
            (
                "pub classical fn f(x: m::sub::T) -> m::sub::T { x }",
                "m::sub",
            ),
            ("pub classical fn f() -> m::Choice { m::Choice::On }", "m"),
            (
                "pub observe fn f() -> Bit { measure_z(adjoint(m::sub::ident)(init0())) }",
                "m::sub",
            ),
            (
                "pub observe fn f() -> Bit { measure_z(m::sub::ident(init0())) }",
                "m::sub",
            ),
        ] {
            assert_eq!(
                referenced_modules(source),
                BTreeSet::from([expected.to_owned()]),
                "{source}"
            );
        }
        assert!(referenced_modules("pub classical fn f() -> Choice { Choice::On }").is_empty());
    }
}
