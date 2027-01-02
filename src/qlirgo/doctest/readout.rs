//! Exact support of a Boolean function of complete Z readouts.
//! Only the example comparison uses this calculation. Keep the accepted
//! source and its measured floating-point distribution unchanged.

use std::collections::{BTreeMap, BTreeSet};

use qleisli::AcceptedProgram;
use qleisli::contract::exact::Exact;
use qleisli::interchange::native::Kernel;
use qleisli::ir::{CircuitAction, ClassicalId, RawOp, RawProgram};
use qleisli::sim::{ExactZeroUnavailable, ExecutableProgram, terminal_exact_zeros};

use ExactZeroUnavailable::{Limit, Unsupported};

// Match the linked 0.3.6 terminal classifier's caps, including the original
// operation count before removing any Boolean operations.
const MAX_BITS: usize = 6;
const MAX_OPERATIONS: usize = 2048;

pub(super) fn profile_hint(program: &AcceptedProgram) -> &'static str {
    let operations = &program.raw().operations;
    if operations
        .iter()
        .any(|op| matches!(op, RawOp::ClassicalBranch { .. }))
    {
        " A classical branch uses feedback outside this profile."
    } else if operations
        .iter()
        .any(|op| matches!(op, RawOp::Reset { .. }))
    {
        " The reset operation is outside this profile."
    } else if operations
        .iter()
        .any(|op| matches!(op, RawOp::Discard { .. }))
    {
        " Each discarded bit counts toward the six-axis bound. For a single bit, try `let _ = measure_z(b)` in place of `discard(b)` to expose the readout."
    } else {
        ""
    }
}

// Bundled CNOT can retain an exact X contract. The terminal classifier
// needs primitive steps. Match the full accepted matrix including phase
// (controls are significant). X is self-adjoint.
fn expose_x(action: &mut CircuitAction) -> bool {
    let CircuitAction::Contract {
        indices, evidence, ..
    } = action
    else {
        return false;
    };
    let matrix = evidence.meaning();
    if indices.len() != 1
        || matrix.rows() != 2
        || matrix.cols() != 2
        || matrix.entries() != [Exact::zero(), Exact::one(), Exact::one(), Exact::zero()]
    {
        return false;
    }
    *action = CircuitAction::Monomial {
        indices: indices.clone(),
        permutation: vec![1, 0],
        phases: vec![0, 0],
    };
    true
}

pub(super) fn exact_zeros(
    program: &AcceptedProgram,
) -> Result<BTreeSet<Vec<bool>>, ExactZeroUnavailable> {
    match terminal_exact_zeros(program) {
        Err(Unsupported) => (),
        result => return result,
    }
    let raw = program.raw();
    if program.has_source_parameters()
        || !raw.classical_inputs.is_empty()
        || !raw.quantum_inputs.is_empty()
        || !raw.quantum_outputs.is_empty()
    {
        return Err(Unsupported);
    }
    if raw.operations.len() > MAX_OPERATIONS || raw.classical_outputs.len() > MAX_BITS {
        return Err(Limit);
    }

    if raw
        .operations
        .iter()
        .any(|op| matches!(op, RawOp::ClassicalBranch { .. } | RawOp::Reset { .. }))
    {
        return Err(Unsupported);
    }
    // Measuring a consumed bit and forgetting the outcome has the same
    // marginal on the other axes as discarding it. Synthetic outcomes must
    // never supply a bit used by the original Boolean readout.
    let defined = raw
        .operations
        .iter()
        .filter_map(|op| match op {
            RawOp::MeasureZ { output, .. }
            | RawOp::ClassicalConst { output, .. }
            | RawOp::ClassicalNot { output, .. }
            | RawOp::ClassicalXor { output, .. }
            | RawOp::ClassicalAnd { output, .. } => Some(*output),
            _ => None,
        })
        .collect::<BTreeSet<_>>();
    let mut fresh = (0..=u32::MAX)
        .map(ClassicalId)
        .filter(|id| !defined.contains(id));
    let mut measured = Vec::new();
    let mut projection = raw.clone();
    let mut normalized = false;
    for op in &mut projection.operations {
        if let RawOp::ApplyUnitary { steps, .. } = op {
            for step in steps {
                normalized |= expose_x(&mut step.action);
            }
        }
        if let RawOp::Discard { input } = op {
            *op = RawOp::MeasureZ {
                input: *input,
                output: fresh.next().ok_or(Limit)?,
            };
        }
    }
    projection.operations.retain(|op| match op {
        RawOp::MeasureZ { output, .. } => {
            measured.push(*output);
            true
        }
        RawOp::ClassicalConst { .. }
        | RawOp::ClassicalNot { .. }
        | RawOp::ClassicalXor { .. }
        | RawOp::ClassicalAnd { .. } => false,
        _ => true,
    });
    if measured.len() > MAX_BITS {
        return Err(Limit);
    }
    if measured.is_empty()
        || (!normalized
            && projection.operations.len() == raw.operations.len()
            && measured == raw.classical_outputs)
    {
        return Err(Unsupported);
    }
    // The projection exposes each measurement exactly once, in operation order.
    // Require fresh native acceptance with the same checker before asking the
    // linked classifier to validate the quantum profile and compute its zeros.
    projection.classical_outputs.clone_from(&measured);
    let mut kernel = Kernel::new(program.checker(), program.edition());
    if let Some(paradigm) = program.coefficient_paradigm() {
        kernel = kernel.with_coefficient_paradigm(paradigm);
    }
    let readout = kernel.accept_raw(projection).map_err(|_| Unsupported)?;
    let zero_words = terminal_exact_zeros(&readout)?;
    map_zeros(raw, &measured, &zero_words)
}

fn words(width: usize) -> impl Iterator<Item = Vec<bool>> {
    (0..1usize << width).map(move |n| (0..width).map(|axis| n & (1 << axis) != 0).collect())
}

fn map_zeros(
    raw: &RawProgram,
    measured: &[ClassicalId],
    zero_words: &BTreeSet<Vec<bool>>,
) -> Result<BTreeSet<Vec<bool>>, ExactZeroUnavailable> {
    // An output is absent iff no nonzero preimage reaches it. Multiple rows
    // may map to one result, and the same SSA bit may occur more than once.
    let mut absent = words(raw.classical_outputs.len()).collect::<BTreeSet<_>>();
    for word in words(measured.len()).filter(|w| !zero_words.contains(w)) {
        let mut values = measured
            .iter()
            .copied()
            .zip(word)
            .collect::<BTreeMap<_, _>>();
        for op in &raw.operations {
            let get = |id: &ClassicalId| values.get(id).copied().ok_or(Unsupported);
            let (output, value) = match op {
                RawOp::ClassicalConst { value, output } => (*output, *value),
                RawOp::ClassicalNot { input, output } => (*output, !get(input)?),
                RawOp::ClassicalXor {
                    left,
                    right,
                    output,
                } => (*output, get(left)? ^ get(right)?),
                RawOp::ClassicalAnd {
                    left,
                    right,
                    output,
                } => (*output, get(left)? & get(right)?),
                _ => continue,
            };
            if values.insert(output, value).is_some() {
                return Err(Unsupported);
            }
        }
        let output = raw
            .classical_outputs
            .iter()
            .map(|id| values.get(id).copied().ok_or(Unsupported))
            .collect::<Result<Vec<_>, _>>()?;
        absent.remove(&output);
    }
    Ok(absent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xor_requires_every_preimage_to_be_zero() {
        let (a, b, p) = (ClassicalId(1), ClassicalId(4), ClassicalId(7));
        let raw = RawProgram {
            quantum_inputs: vec![],
            classical_inputs: vec![a, b],
            quantum_outputs: vec![],
            classical_outputs: vec![p],
            operations: vec![RawOp::ClassicalXor {
                left: a,
                right: b,
                output: p,
            }],
            declared_effect: qleisli::ir::Effect::Observe,
        };
        let mut zeros = BTreeSet::from([vec![true, false]]);
        assert!(map_zeros(&raw, &[a, b], &zeros).unwrap().is_empty());
        zeros.insert(vec![false, true]);
        assert_eq!(
            map_zeros(&raw, &[a, b], &zeros).unwrap(),
            BTreeSet::from([vec![true]])
        );
    }
}
