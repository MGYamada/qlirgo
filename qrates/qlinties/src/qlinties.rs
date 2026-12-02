//! Advisory linting of the same frozen sources accepted by the ordinary checker.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::PathBuf;

use qleisli::frontend::ast::{
    AxisSelection, BasisExpr, BasisExprKind, Block, CoherentArm, Count, Decl, Expr, ExprKind,
    FnBody, Ident, Module, NatKind, Natural, Pattern, PatternKind, Predicate, QuantumLabel,
    Requirement, Span, StaticOp, StaticOpKind, StaticParamKind, StmtKind, Type, TypeDeclKind,
    TypeKind,
};
use qleisli::frontend::lexer::{TokenKind, lex};
use qleisli::frontend::project::{ModuleOrigin, Project};
use serde_json::json;

use super::adapter;
use super::policy::{CapturedPolicy, Policy};
use super::rules::{
    self, ABSOLUTE_PATHS, DOUBLE_INVERSE, DOUBLE_NEGATION, NEEDLESS_BOOL, REDUNDANT_REPEAT_ONE,
    Rule, UNUSED_IMPORT,
};
use crate::report::{Diagnostic, Location, Report, coordinates, path_argument, tool_info};
use crate::snapshot::{Files, FrozenSources};

const FORMAT: &str = "qlinties.result";
const HELP: &str = "qlinties <source-root> [--format=json] [--lint-config=PATH] [--deny-warnings] [--no-inherited-manifests]\nqlinties --list-rules [--format=json]\nqlinties --explain ID [--format=json]\nqlinties --version [--format=json]\nqlinties --help [--format=json]\n\nCheck frozen Qleisli sources before emitting advisory lint diagnostics.\nNo source rewriting or mathematical evidence is produced.";

struct Options {
    source_root: Option<PathBuf>,
    lint_config: Option<PathBuf>,
    deny_warnings: bool,
    no_inherited_manifests: bool,
    help: bool,
    version: bool,
    list_rules: bool,
    explain: Option<String>,
}

fn usage(message: &str) -> Report {
    Report::fail(
        FORMAT,
        "lint",
        Diagnostic::error("invalid_arguments", "usage", message),
        2,
    )
}

fn options(args: &[OsString]) -> Result<Options, Box<Report>> {
    let mut options = Options {
        source_root: None,
        lint_config: None,
        deny_warnings: false,
        no_inherited_manifests: false,
        help: false,
        version: false,
        list_rules: false,
        explain: None,
    };
    let mut format_seen = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--format=json") if !format_seen => format_seen = true,
            Some("--deny-warnings") if !options.deny_warnings => options.deny_warnings = true,
            Some("--no-inherited-manifests") if !options.no_inherited_manifests => {
                options.no_inherited_manifests = true;
            }
            Some("--help") if !options.help => options.help = true,
            Some("--version") if !options.version => options.version = true,
            Some("--list-rules") if !options.list_rules => options.list_rules = true,
            Some(argument)
                if options.lint_config.is_none()
                    && (argument == "--lint-config" || argument.starts_with("--lint-config=")) =>
            {
                options.lint_config = Some(
                    path_argument("--lint-config", argument, &mut args)
                        .map_err(|message| Box::new(usage(&message)))?,
                );
            }
            Some(argument)
                if options.explain.is_none()
                    && (argument == "--explain" || argument.starts_with("--explain=")) =>
            {
                let id = match argument.strip_prefix("--explain=") {
                    Some(id) => Some(id),
                    None => args.next().and_then(|value| value.to_str()),
                };
                let Some(id) = id.filter(|id| !id.is_empty() && !id.starts_with('-')) else {
                    return Err(Box::new(usage(
                        "--explain requires a nonempty UTF-8 rule ID.",
                    )));
                };
                options.explain = Some(id.to_owned());
            }
            _ if arg.to_string_lossy().starts_with('-') => {
                return Err(Box::new(usage("Unknown, repeated, or malformed option.")));
            }
            _ if arg.is_empty() => {
                return Err(Box::new(usage("The source root must not be empty.")));
            }
            _ if options.source_root.is_some() => {
                return Err(Box::new(usage("Only one source root may be supplied.")));
            }
            _ => options.source_root = Some(PathBuf::from(arg)),
        }
    }
    let special_count = [
        options.help,
        options.version,
        options.list_rules,
        options.explain.is_some(),
    ]
    .into_iter()
    .filter(|value| *value)
    .count();
    if special_count > 0 {
        if special_count > 1
            || options.source_root.is_some()
            || options.deny_warnings
            || options.lint_config.is_some()
            || options.no_inherited_manifests
        {
            return Err(Box::new(usage(
                "Help, version, rule listing, and explanations must be used separately, without lint arguments.",
            )));
        }
    } else if options.source_root.is_none() {
        return Err(Box::new(usage(
            "A source root is required. Use --help for usage.",
        )));
    }
    Ok(options)
}

/// Handle CLI arguments without process-global state or a host-language runner.
pub fn run(args: &[OsString]) -> Report {
    let options = match options(args) {
        Ok(options) => options,
        Err(report) => return *report,
    };
    if options.help {
        return Report::ok(FORMAT, "help", json!({ "help": HELP }));
    }
    if options.version {
        return match tool_info("qlinties", super::VERSION) {
            Ok(tool) => Report::ok(FORMAT, "version", json!({ "tool": tool })),
            Err(diagnostic) => Report::fail(FORMAT, "version", diagnostic, 1),
        };
    }
    if options.list_rules {
        return match tool_info("qlinties", super::VERSION) {
            Ok(tool) => {
                let mut catalog = rules::catalog();
                catalog["tool"] = tool;
                Report::ok(FORMAT, "list-rules", catalog)
            }
            Err(diagnostic) => Report::fail(FORMAT, "list-rules", diagnostic, 1),
        };
    }
    if let Some(id) = options.explain {
        return explain(&id);
    }
    let Some(root) = options.source_root else {
        return usage("A source root is required.");
    };
    let input = match adapter::CapturedCheckInput::capture_from_root(
        &root,
        !options.no_inherited_manifests,
    ) {
        Ok(input) => input,
        Err(diagnostic) => return Report::fail(FORMAT, "lint", diagnostic, 1),
    };
    let policy = match options
        .lint_config
        .as_deref()
        .map(CapturedPolicy::capture)
        .transpose()
    {
        Ok(policy) => policy,
        Err(diagnostic) => return Report::fail(FORMAT, "lint", diagnostic, 1),
    };
    analyze(
        input.sources(),
        input.configuration(),
        options.deny_warnings,
        policy.as_ref(),
    )
}

fn explain(id: &str) -> Report {
    let Some(rule) = rules::find(id) else {
        return Report::fail(
            FORMAT,
            "explain",
            Diagnostic::error(
                "unknown_rule",
                "usage",
                format!("Unknown qlinties rule {id:?}. Use --list-rules to show rule IDs."),
            ),
            2,
        );
    };
    match tool_info("qlinties", super::VERSION) {
        Ok(tool) => Report::ok(
            FORMAT,
            "explain",
            json!({
                "catalog_version": rules::CATALOG_VERSION,
                "explanation": {
                    "id": rule.id,
                    "description": rule.description,
                    "rationale": rule.rationale,
                    "correction": rule.suggestion,
                },
                "tool": tool,
            }),
        ),
        Err(diagnostic) => Report::fail(FORMAT, "explain", diagnostic, 1),
    }
}

fn analyze(
    sources: &FrozenSources,
    configuration: &Files,
    deny_warnings: bool,
    configured: Option<&CapturedPolicy>,
) -> Report {
    let tool = match tool_info("qlinties", super::VERSION) {
        Ok(tool) => tool,
        Err(diagnostic) => return Report::fail(FORMAT, "lint", diagnostic, 1),
    };
    let bound_result = |step| {
        let mut result = json!({
            "source_count": sources.count(),
            "source_id": sources.source_id(),
            "qleisli_check": step,
            "tool": tool,
        });
        if let Some(configured) = configured {
            result["lint_config_id"] = json!(configured.id());
        }
        result
    };
    let checked = match adapter::check(sources, configuration) {
        Ok(checked) => checked,
        Err(diagnostic) if diagnostic.category != "compiler" || sources.count() == 0 => {
            return Report::fail(FORMAT, "lint", diagnostic, 1);
        }
        Err(diagnostic) => {
            let mut report = Report::fail(FORMAT, "lint", diagnostic, 1);
            report.envelope.result = Some(bound_result(json!({
                "status":"failed", "reason":"compiler_error",
            })));
            return report;
        }
    };
    let defaults = Policy::default();
    let policy = configured.map(CapturedPolicy::policy).unwrap_or(&defaults);
    let diagnostics = match checked.project() {
        Some(project) => match lint_project(project, sources, policy) {
            Ok(diagnostics) => diagnostics,
            Err(diagnostic) => return Report::fail(FORMAT, "lint", diagnostic, 1),
        },
        None => Vec::new(),
    };
    let denied = diagnostics.iter().any(|diagnostic| {
        diagnostic.severity == "error" || (deny_warnings && diagnostic.severity == "warning")
    });
    let mut report = Report::ok(FORMAT, "lint", bound_result(checked.qleisli_check()));
    report.envelope.diagnostics = diagnostics;
    if denied {
        report.envelope.outcome = "error".to_owned();
        report.exit_code = 1;
    }
    report
}

fn lint_project(
    project: &Project,
    sources: &FrozenSources,
    policy: &Policy,
) -> Result<Vec<Diagnostic>, Diagnostic> {
    let mut diagnostics = Vec::new();
    for module in project.modules.values() {
        if module.origin != ModuleOrigin::Local {
            continue;
        }
        let path = module
            .path
            .strip_prefix(&project.root)
            .ok()
            .and_then(|path| path.to_str())
            .map(|path| path.replace('\\', "/"))
            .ok_or_else(|| {
                Diagnostic::error("snapshot_mismatch", "tool", "Invalid checked source path.")
            })?;
        if sources.files().get(&path).map(Vec::as_slice) != Some(module.source.as_bytes()) {
            return Err(Diagnostic::error(
                "snapshot_mismatch",
                "tool",
                "Checked source bytes do not match the captured source snapshot.",
            ));
        }
        let mut visitor = Visitor::default();
        visitor.module(&module.ast);
        let mut emit = |rule: &Rule, span, message, suggestion: Option<&str>| {
            let Some(severity) = policy
                .level(rule, &path, span, Some(&module.ast))
                .severity()
            else {
                return false;
            };
            diagnostics.push(lint_diagnostic(
                rule,
                &path,
                &module.source,
                span,
                severity,
                message,
                suggestion.unwrap_or(rule.suggestion),
            ));
            true
        };
        let mut reported_qualified_imports = BTreeSet::new();
        for call in &visitor.qualified_calls {
            let Some((origin, short)) = call.text.rsplit_once("::") else {
                continue;
            };
            if !visitor.binders.contains(short)
                && module.imports.get(short).is_some_and(|import| {
                    import.module == origin
                        && import.name == short
                        && matches!(
                            import.kind,
                            qleisli::frontend::project::ImportKind::Function(_)
                        )
                })
                && emit(
                    &ABSOLUTE_PATHS,
                    call.span,
                    format!("Call uses a qualified path for the imported declaration `{short}`."),
                    None,
                )
            {
                reported_qualified_imports.insert(short);
            }
        }
        let imports = &module.ast.uses;
        for (index, import) in imports.iter().enumerate() {
            // A public reexport may be used externally even without a local call.
            if import.public {
                continue;
            }
            let Some(name) = import.path.last() else {
                continue;
            };
            if !visitor.names.contains(&name.text) {
                // The parser expands a group into adjacent leaves sharing a statement span.
                let shared_group = index
                    .checked_sub(1)
                    .is_some_and(|previous| imports[previous].span == import.span)
                    || imports
                        .get(index + 1)
                        .is_some_and(|next| next.span == import.span);
                let suffix = &module.source[name.span.end..import.span.end];
                let grouped = shared_group
                    || (suffix.contains('}')
                        && lex(suffix).is_ok_and(|tokens| {
                            tokens.iter().any(|token| token.kind == TokenKind::RBrace)
                        }));
                let has_reported_call = reported_qualified_imports.contains(name.text.as_str());
                let message = if has_reported_call {
                    format!(
                        "Import `{}` is unused because the reported calls are qualified.",
                        name.text
                    )
                } else {
                    format!("Import `{}` has no possible use in this module.", name.text)
                };
                let suggestion = if has_reported_call {
                    Some("Keep this import and use its short name in the reported qualified calls.")
                } else {
                    shared_group.then_some("Remove only this member from the grouped import.")
                };
                emit(
                    &UNUSED_IMPORT,
                    if grouped { name.span } else { import.span },
                    message,
                    suggestion,
                );
            }
        }
        for finding in visitor.findings {
            let message = match finding.id {
                "redundant_repeat_one" => "Repeating an operation once is redundant.",
                "double_inverse" => "Taking the inverse twice is redundant.",
                "double_negation" => "Negating a Bit twice is redundant.",
                "needless_bool" => "The conditional branches produce opposite literal Bits.",
                _ => unreachable!("the visitor produces only known lint rules"),
            };
            emit(
                rules::find(finding.id).expect("registered lint rule"),
                finding.span,
                message.to_owned(),
                None,
            );
        }
    }
    diagnostics.sort_by(|a, b| {
        a.primary
            .as_ref()
            .map(|location| (location.path.as_str(), location.start, location.end))
            .cmp(
                &b.primary
                    .as_ref()
                    .map(|location| (location.path.as_str(), location.start, location.end)),
            )
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(diagnostics)
}

fn lint_diagnostic(
    rule: &Rule,
    path: &str,
    source: &str,
    span: Span,
    severity: &str,
    message: String,
    suggestion: &str,
) -> Diagnostic {
    let (line, column) = coordinates(source, span.start);
    Diagnostic {
        id: rule.id.to_owned(),
        category: "lint".to_owned(),
        severity: severity.to_owned(),
        primary: Some(Box::new(Location {
            path: path.to_owned(),
            start: span.start,
            end: span.end,
            line,
            column,
        })),
        message,
        suggestion: Some(suggestion.into()),
    }
}

struct Finding {
    id: &'static str,
    span: Span,
}

#[derive(Default)]
struct Visitor {
    names: BTreeSet<String>,
    binders: BTreeSet<String>,
    qualified_calls: Vec<Ident>,
    findings: Vec<Finding>,
}

impl Visitor {
    fn coherent_arm(&mut self, arm: &CoherentArm) {
        match arm {
            CoherentArm::Operation(operation) => self.static_op(operation),
            CoherentArm::Block(block) => self.block(block),
        }
    }

    fn name(&mut self, name: &Ident) {
        self.names.insert(name.text.clone());
    }

    fn binder(&mut self, name: &Ident) {
        self.name(name);
        self.binders.insert(name.text.clone());
    }

    fn call(&mut self, callee: &Ident) {
        self.name(callee);
        if callee.text.contains("::") {
            self.qualified_calls.push(callee.clone());
        }
    }

    fn module(&mut self, module: &Module) {
        for decl in &module.type_decls {
            if let TypeDeclKind::Record { fields } = &decl.kind {
                for field in fields {
                    self.ty(&field.ty);
                }
            }
        }
        for decl in &module.decls {
            self.decl(decl);
        }
    }

    fn decl(&mut self, decl: &Decl) {
        self.binders.insert(decl.name.text.clone());
        // Binder names deliberately count as possible use under shadowing.
        for parameter in &decl.static_params {
            self.binder(&parameter.name);
            match &parameter.kind {
                StaticParamKind::Natural | StaticParamKind::Basis => {}
                StaticParamKind::Operation {
                    basis,
                    codomain,
                    meaning,
                } => {
                    self.ty(basis);
                    if let Some(codomain) = codomain {
                        self.ty(codomain);
                    }
                    if let Some(meaning) = meaning {
                        self.name(meaning);
                    }
                }
            }
        }
        for requirement in &decl.requires {
            match requirement {
                Requirement::Access(constraint) => self.name(&constraint.name),
                Requirement::Predicate(predicate) => self.predicate(predicate),
            }
        }
        for parameter in &decl.params {
            self.pattern(&parameter.pattern);
            self.ty(&parameter.ty);
        }
        if let Some(domain) = &decl.meaning_domain {
            self.ty(domain);
        }
        self.ty(&decl.return_type);
        match &decl.body {
            FnBody::Natural(natural) => self.natural(natural),
            FnBody::Meaning { function, .. } | FnBody::MeaningReference { function } => {
                self.name(function);
            }
            FnBody::MeaningCompose { first, second } => {
                self.name(first);
                self.name(second);
            }
            FnBody::MeaningTensor { left, right } => {
                self.name(left);
                self.name(right);
            }
            FnBody::Basis(expression) => self.basis(expression),
            FnBody::Quantum(block) => self.block(block),
        }
    }

    fn ty(&mut self, ty: &Type) {
        match &ty.kind {
            TypeKind::Unit | TypeKind::Bit => {}
            TypeKind::Bits(size) => self.natural(size),
            TypeKind::Named(name) => self.name(name),
            TypeKind::Q(basis) => self.ty(basis),
            TypeKind::Tuple(items) => {
                for item in items {
                    self.ty(item);
                }
            }
        }
    }

    fn natural(&mut self, natural: &Natural) {
        match &natural.kind {
            NatKind::Number(_) => {}
            NatKind::Name(name) => {
                self.names.insert(name.clone());
            }
            NatKind::Call { callee, arguments } => {
                self.name(callee);
                for argument in arguments {
                    self.natural(argument);
                }
            }
            NatKind::Add(left, right) | NatKind::Sub(left, right) | NatKind::Mul(left, right) => {
                self.natural(left);
                self.natural(right);
            }
        }
    }

    fn predicate(&mut self, predicate: &Predicate) {
        self.natural(&predicate.left);
        self.natural(&predicate.right);
    }

    fn pattern(&mut self, pattern: &Pattern) {
        match &pattern.kind {
            PatternKind::Name(name) => self.binder(name),
            PatternKind::Wildcard => {}
            PatternKind::Tuple(items) => {
                for item in items {
                    self.pattern(item);
                }
            }
        }
    }

    fn block(&mut self, block: &Block) {
        for statement in &block.statements {
            match &statement.kind {
                StmtKind::StaticLet { name, value } => {
                    self.binder(name);
                    self.natural(value);
                }
                StmtKind::Let { pattern, value } | StmtKind::MutableLet { pattern, value, .. } => {
                    self.pattern(pattern);
                    self.expr(value);
                }
                StmtKind::Assign { target, value } => {
                    self.name(target);
                    self.expr(value);
                }
                StmtKind::Expr(expression) => self.expr(expression),
            }
        }
        self.expr(&block.result);
    }

    fn basis(&mut self, expression: &BasisExpr) {
        match &expression.kind {
            BasisExprKind::Match(selection) => {
                self.basis(&selection.scrutinee);
                for arm in &selection.arms {
                    self.name(&arm.label.type_name);
                    self.basis(&arm.body);
                }
            }
            BasisExprKind::Variant(value) => self.name(&value.type_name),
            BasisExprKind::Record(record) => {
                self.name(&record.type_name);
                for field in &record.fields {
                    self.basis(&field.value);
                }
            }
            BasisExprKind::Field { receiver, .. } | BasisExprKind::BitIndex { receiver, .. } => {
                self.basis(receiver);
            }
            BasisExprKind::Name(name) => self.name(name),
            BasisExprKind::Bit(_) | BasisExprKind::Unit => {}
            BasisExprKind::Tuple(items) => {
                for item in items {
                    self.basis(item);
                }
            }
            BasisExprKind::Call { callee, args } => {
                self.call(callee);
                for arg in args {
                    self.basis(arg);
                }
            }
            BasisExprKind::Not(inner) => {
                if matches!(inner.kind, BasisExprKind::Not(_)) {
                    self.findings.push(Finding {
                        id: DOUBLE_NEGATION.id,
                        span: expression.span,
                    });
                }
                self.basis(inner);
            }
            BasisExprKind::Xor(a, b) | BasisExprKind::And(a, b) => {
                self.basis(a);
                self.basis(b);
            }
        }
    }

    fn static_op(&mut self, operation: &StaticOp) {
        match &operation.kind {
            StaticOpKind::Name(name) => self.name(name),
            StaticOpKind::Type(ty) => self.ty(ty),
            StaticOpKind::Natural(natural) => self.natural(natural),
            StaticOpKind::Specialize { name, arguments } => {
                self.name(name);
                for argument in arguments {
                    self.static_op(argument);
                }
            }
            StaticOpKind::Bind {
                implementation,
                meaning,
            } => {
                self.name(implementation);
                self.name(meaning);
            }
            StaticOpKind::Inverse(inner) => {
                if matches!(inner.kind, StaticOpKind::Inverse(_)) {
                    self.findings.push(Finding {
                        id: DOUBLE_INVERSE.id,
                        span: operation.span,
                    });
                }
                self.static_op(inner);
            }
            StaticOpKind::Controlled(inner) => self.static_op(inner),
            StaticOpKind::Repeat(count, inner) => {
                // Preserve the literal-one rule; do not evaluate natural formulas.
                if matches!(count, Count::Natural(natural) if natural.kind == NatKind::Number(1)) {
                    self.findings.push(Finding {
                        id: REDUNDANT_REPEAT_ONE.id,
                        span: operation.span,
                    });
                }
                match count {
                    Count::Natural(natural) | Count::Power(natural) => self.natural(natural),
                }
                self.static_op(inner);
            }
            StaticOpKind::Then(a, b)
            | StaticOpKind::Tensor(a, b)
            | StaticOpKind::Conjugate(a, b) => {
                self.static_op(a);
                self.static_op(b);
            }
        }
    }

    fn expr(&mut self, expression: &Expr) {
        match &expression.kind {
            ExprKind::Match(selection) => {
                self.expr(&selection.scrutinee);
                for arm in &selection.arms {
                    self.name(&arm.label.type_name);
                    self.block(&arm.body);
                }
            }
            ExprKind::Variant(value) => self.name(&value.type_name),
            ExprKind::Record(record) => {
                self.name(&record.type_name);
                for field in &record.fields {
                    self.expr(&field.value);
                }
            }
            ExprKind::Field { receiver, .. } => self.expr(receiver),
            ExprKind::UnsupportedClosure(closure) => {
                for parameter in &closure.parameters {
                    self.pattern(parameter);
                }
                self.block(&closure.body);
            }
            ExprKind::AccessCall {
                callee,
                static_args,
                args,
            } => {
                self.call(callee);
                for argument in static_args {
                    self.static_op(argument);
                }
                for argument in args {
                    self.expr(&argument.value);
                    if let Some(selection) = argument.selection() {
                        match selection {
                            AxisSelection::Index(index) => self.natural(index),
                            AxisSelection::Range { start, end } => {
                                self.natural(start);
                                self.natural(end);
                            }
                        }
                    }
                }
            }
            ExprKind::ApplyStatic { operation, input } | ExprKind::Adjoint { operation, input } => {
                self.static_op(operation);
                self.expr(input);
            }
            ExprKind::ApplyContract {
                implementation,
                specification,
                input,
            } => {
                self.name(implementation);
                self.name(specification);
                self.expr(input);
            }
            ExprKind::RepeatStatic {
                count,
                function,
                input,
            } => {
                if *count == 1 {
                    self.findings.push(Finding {
                        id: REDUNDANT_REPEAT_ONE.id,
                        span: expression.span,
                    });
                }
                self.name(function);
                self.expr(input);
            }
            ExprKind::QuantumMatch(selection) => {
                self.expr(&selection.selector);
                self.expr(&selection.target);
                for arm in &selection.arms {
                    if let QuantumLabel::Variant(value) = &arm.label {
                        self.name(&value.type_name);
                    }
                    self.coherent_arm(&arm.body);
                }
            }
            ExprKind::QuantumIf {
                control,
                target,
                zero,
                one,
            } => {
                self.expr(control);
                self.expr(target);
                self.coherent_arm(zero);
                self.coherent_arm(one);
            }
            ExprKind::Controlled { operation, args } => {
                self.static_op(operation);
                for argument in args {
                    self.expr(argument);
                }
            }
            ExprKind::StaticIf {
                predicate,
                then_branch,
                else_branch,
            } => {
                self.predicate(predicate);
                self.block(then_branch);
                self.block(else_branch);
            }
            ExprKind::StaticFold {
                index,
                start,
                end,
                carry,
                initial,
                body,
                ..
            } => {
                self.binder(index);
                self.natural(start);
                self.natural(end);
                self.pattern(carry);
                self.expr(initial);
                self.block(body);
            }
            ExprKind::Name(name) => self.name(name),
            ExprKind::Bit(_) | ExprKind::Unit => {}
            ExprKind::Tuple(items) => {
                for item in items {
                    self.expr(item);
                }
            }
            ExprKind::Not(inner) => {
                if matches!(inner.kind, ExprKind::Not(_)) {
                    self.findings.push(Finding {
                        id: DOUBLE_NEGATION.id,
                        span: expression.span,
                    });
                }
                self.expr(inner);
            }
            ExprKind::And(a, b) | ExprKind::Xor(a, b) => {
                self.expr(a);
                self.expr(b);
            }
            ExprKind::Call {
                callee,
                static_args,
                args,
            } => {
                self.call(callee);
                for arg in static_args {
                    self.static_op(arg);
                }
                for arg in args {
                    self.expr(arg);
                }
            }
            ExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                if then_branch.statements.is_empty()
                    && else_branch.statements.is_empty()
                    && matches!((&then_branch.result.kind, &else_branch.result.kind),
                        (ExprKind::Bit(first), ExprKind::Bit(second)) if first != second)
                {
                    self.findings.push(Finding {
                        id: NEEDLESS_BOOL.id,
                        span: expression.span,
                    });
                }
                self.expr(condition);
                self.block(then_branch);
                self.block(else_branch);
            }
            ExprKind::CoherentLift {
                binder,
                input,
                basis,
            } => {
                self.pattern(binder);
                self.expr(input);
                self.basis(basis);
            }
            ExprKind::Workspace(scope) => {
                self.expr(&scope.data);
                if let Some(dirty) = &scope.dirty {
                    self.expr(dirty);
                }
                self.binder(&scope.logical);
                self.binder(&scope.data_binder);
                self.binder(&scope.scratch_binder);
                self.block(&scope.body);
            }
            ExprKind::WithComputed {
                source,
                function,
                static_args,
                binder,
                body,
            } => {
                self.expr(source);
                self.name(function);
                for argument in static_args {
                    self.static_op(argument);
                }
                self.binder(binder);
                self.block(body);
            }
            ExprKind::CertifiedComputed {
                source,
                function,
                static_args,
                logical,
                data_binder,
                ancilla_binder,
                body,
            } => {
                self.expr(source);
                self.name(function);
                for argument in static_args {
                    self.static_op(argument);
                }
                self.binder(logical);
                self.binder(data_binder);
                self.binder(ancilla_binder);
                self.block(body);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::Files;

    #[test]
    fn frozen_sources_remain_bound_after_the_original_changes() {
        let root = tempfile::tempdir().unwrap();
        let source = "use std::gate::x; unitary fn identity(q:Q<Bit>)->Q<Bit>{q}";
        std::fs::write(root.path().join("module.qli"), source).unwrap();
        std::fs::write(
            root.path().join("Qlirgo.toml"),
            "schema-version=2\n[qrate]\nedition=\"2026\"\n",
        )
        .unwrap();
        let input = adapter::CapturedCheckInput::capture(root.path()).unwrap();
        let frozen = input.sources();
        std::fs::write(root.path().join("module.qli"), "invalid source").unwrap();
        let report = analyze(frozen, input.configuration(), false, None);
        assert_eq!(report.exit_code, 0);
        assert_eq!(report.envelope.diagnostics[0].id, "unused_import");
        assert_eq!(
            report.envelope.result.as_ref().unwrap()["source_id"],
            frozen.source_id()
        );
    }

    #[test]
    fn scalar_coordinates_count_crlf_once() {
        let source = "// 雪\r\n// é\r\n α constructor";
        assert_eq!(
            coordinates(source, source.find("constructor").unwrap()),
            (3, 4)
        );
    }

    #[test]
    fn a_frozen_empty_input_skips_the_compiler() {
        let source = FrozenSources::from_files(Files::new()).unwrap();
        let report = analyze(&source, &Files::new(), true, None);
        assert_eq!(report.exit_code, 0);
        let result = report.envelope.result.as_ref().unwrap();
        assert_eq!(result["source_count"], 0);
        assert_eq!(result["qleisli_check"]["status"], "not_run");
    }

    #[test]
    fn an_empty_input_with_invalid_explicit_configuration_is_not_a_source_check() {
        let source = FrozenSources::from_files(Files::new()).unwrap();
        let configuration = Files::from([(
            "Qlirgo.toml".to_owned(),
            b"schema-version=2\n[qrate]\nedition='2027'\n".to_vec(),
        )]);
        let report = analyze(&source, &configuration, false, None);
        assert_eq!(report.exit_code, 1);
        assert_eq!(report.envelope.version, 1);
        assert!(report.envelope.result.is_none());
        assert_eq!(report.envelope.diagnostics.len(), 1);
        assert_eq!(report.envelope.diagnostics[0].category, "compiler");
        assert!(report.envelope.diagnostics[0].primary.is_none());
        assert!(report.envelope.diagnostics[0].message.contains("2027"));
    }

    // These parser/visitor tests check lexical coverage, not Qleisli acceptance.
    #[test]
    fn nominal_forms_visit_references_without_counting_member_labels() {
        let source = r#"struct Shape { pub member_only: FieldType, hidden_field: Bits<field_width> }
enum Local { VariantOnly, Other }
classical fn basis_value() -> Unit {
    match basis_input {
        BasisArm::Left => BasisRecord { member_only: basis_call(BasisValue::Only) }.member_only,
        BasisArm::Right => basis_fallback
    }
}
fn runtime_value() -> Unit {
    let record = RuntimeRecord { member_only: RuntimeValue::Only };
    match record.member_only {
        RuntimeArm::Left => { power(operation, 1)(runtime_input) },
        RuntimeArm::Right => { runtime_call(runtime_fallback) }
    }
}
"#;
        let syntax = qleisli::frontend::parser::parse_module(source).unwrap();
        let mut visitor = Visitor::default();
        visitor.module(&syntax);
        for name in "FieldType field_width basis_input BasisArm BasisRecord basis_call BasisValue basis_fallback RuntimeRecord RuntimeValue RuntimeArm operation runtime_input runtime_call runtime_fallback".split_whitespace() {
            assert!(visitor.names.contains(name), "missing possible use: {name}");
        }
        for member in [
            "member_only",
            "hidden_field",
            "VariantOnly",
            "Other",
            "Left",
            "Right",
            "Only",
        ] {
            assert!(
                !visitor.names.contains(member),
                "member is not an import use: {member}"
            );
        }
        let findings: Vec<_> = visitor
            .findings
            .iter()
            .map(|finding| (finding.id, &source[finding.span.start..finding.span.end]))
            .collect();
        assert_eq!(findings, [(REDUNDANT_REPEAT_ONE.id, "power(operation, 1)")]);
    }

    #[test]
    fn bit_index_and_scoped_forms_keep_possible_import_uses() {
        let source = r#"classical fn bit() -> Bit { basis_receiver[0] }
fn computed() -> Unit { with_computed(source, predicate[predicate_width]) { |flag| flag } }
fn certified() -> Unit {
    with_computed(source, equation[type(Bits<equation_width>)], logical) { |data, scratch| (data, scratch) }
}
fn workspace() -> Unit {
    let prepared = clean(workspace_input, clean_logical) { |state, work| clean_body(state, work) };
    dirty(prepared, incoming_scratch, dirty_logical) { |owner, auxiliary| dirty_body(owner, auxiliary) }
}
"#;
        let syntax = qleisli::frontend::parser::parse_module(source).unwrap();
        let mut visitor = Visitor::default();
        visitor.module(&syntax);
        for name in [
            "basis_receiver",
            "predicate_width",
            "equation_width",
            "workspace_input",
            "clean_logical",
            "clean_body",
            "incoming_scratch",
            "dirty_logical",
            "dirty_body",
        ] {
            assert!(visitor.names.contains(name), "missing possible use: {name}");
        }
        assert!(visitor.findings.is_empty());
    }

    #[test]
    fn quantum_match_visits_both_inputs_all_labels_and_operations() {
        let source = r#"fn nominal() -> Unit {
    qmatch(select(selector_input), power(target_op, 1)(target_input)) {
        EnumOnly::Third => third,
        alias::Choice::First => other::first,
        EnumOnly::Second => second
    }
}
fn ordinals() -> Unit { qmatch(ordinal_selector, ordinal_target) { 3 => d, 0 => a, 2 => c, 1 => b } }
"#;
        let syntax = qleisli::frontend::parser::parse_module(source).unwrap();
        let mut visitor = Visitor::default();
        visitor.module(&syntax);
        for name in "select selector_input target_op target_input EnumOnly alias::Choice third other::first second ordinal_selector ordinal_target a b c d".split_whitespace() {
            assert!(visitor.names.contains(name), "missing possible use: {name}");
        }
        for label in ["Third", "First", "Second", "0", "1", "2", "3"] {
            assert!(!visitor.names.contains(label));
        }
        assert_eq!(visitor.findings.len(), 1);
        assert_eq!(visitor.findings[0].id, REDUNDANT_REPEAT_ONE.id);
        assert_eq!(
            &source[visitor.findings[0].span.start..visitor.findings[0].span.end],
            "power(target_op, 1)"
        );
    }

    #[test]
    fn current_declaration_forms_keep_possible_import_uses() {
        let source = r#"static fn size[const n: Nat]() -> Nat { dimension[n]() + offset - adjustment * factor }
classical fn label(q: Bit) -> Bit { flip(q) }
meaning reference_target: Bit = reference(reference_op);
meaning composition_target: Bit = compose(first, second);
meaning tensor_target: (Bit, Bit) = tensor(left, right);
meaning phase_target: Unit = phase_by(phase_body);
fn typed[const B: Basis, const U: Op<B -> Bits<width>, specification>, const n: Nat](q: Q<Bits<input_width>>) -> Q<Bits<output_width>> requires Applicable(U), Adjointable(U), Controllable(U), n >= threshold { q }
"#;
        let syntax = qleisli::frontend::parser::parse_module(source).unwrap();
        let mut visitor = Visitor::default();
        for decl in &syntax.decls {
            visitor.decl(decl);
        }
        for name in "n dimension offset adjustment factor flip reference_op first second left right phase_body B U width specification input_width output_width threshold".split_whitespace() {
            assert!(visitor.names.contains(name), "missing possible use: {name}");
        }
        assert!(!visitor.names.contains("unused"));
        assert!(visitor.findings.is_empty());
    }

    #[test]
    fn current_operation_forms_keep_names_and_complete_constructor_spans() {
        let source = r#"// λ
fn expressions(q: Q<Bit>) -> Q<Bit> {
    static let local = dimension[extent]();
    let a = invoke[type(Bits<arity>), specialized[extent], then_op(first_op, second_op), tensor_op(left_op, right_op), conjugate_op(before_op, after_op), checked_op(implementation, specification), 1 + increment](q);
    let b = invoke[adjoint(adjoint(operation))](adjoint(single_operation)(a));
    let c = power(repeatable, 1)(b);
    let d = power(repeatable, 2^exponent)(c);
    let e = controlled(controlled(operation))(control, d);
    let f = visit[selector](excl e[index], ctrl other[begin..end]);
    if static check_limit > ceiling {
        for static i in floor..upper carry value = f { yield value }
    } else {
        qfor static j in floor..upper carry other_value = fallback { yield other_value }
    }
}
"#;
        let syntax = qleisli::frontend::parser::parse_module(source).unwrap();
        let mut visitor = Visitor::default();
        visitor.decl(&syntax.decls[0]);
        for name in "local dimension extent invoke arity specialized first_op second_op left_op right_op before_op after_op implementation specification increment operation single_operation repeatable exponent control visit selector index other begin end check_limit ceiling i j floor upper value other_value fallback".split_whitespace() {
            assert!(visitor.names.contains(name), "missing possible use: {name}");
        }
        let findings: Vec<_> = visitor
            .findings
            .iter()
            .map(|finding| (finding.id, &source[finding.span.start..finding.span.end]))
            .collect();
        assert_eq!(
            findings,
            [
                (DOUBLE_INVERSE.id, "adjoint(adjoint(operation))"),
                (REDUNDANT_REPEAT_ONE.id, "power(repeatable, 1)"),
            ]
        );
        // A natural expression or exponent is not evaluated by the literal-one lint.
        let nonliteral =
            "fn f(q: Q<Bit>) -> Q<Bit> { let a = power(op, 1 + 0)(q); power(op, 2^0)(a) }";
        let syntax = qleisli::frontend::parser::parse_module(nonliteral).unwrap();
        let mut visitor = Visitor::default();
        visitor.decl(&syntax.decls[0]);
        assert!(visitor.findings.is_empty());
    }

    #[test]
    fn retained_diagnostic_syntax_is_traversed_without_becoming_accepted() {
        let source = r#"fn diagnostic() -> Unit {
    let mut shadow = first;
    shadow = replacement;
    let closure = |captured| { captured and external };
    ()
}
"#;
        let syntax = qleisli::frontend::parser::parse_module(source).unwrap();
        let mut visitor = Visitor::default();
        visitor.decl(&syntax.decls[0]);
        for name in "shadow first replacement closure captured external".split_whitespace() {
            assert!(visitor.names.contains(name), "missing lexical name: {name}");
        }
        assert!(visitor.findings.is_empty());
        // analyze still requires ordinary checker success before invoking this visitor.
    }
}
