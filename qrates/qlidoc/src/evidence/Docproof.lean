import Qleisli.QftGraph
import Lean.Util.CollectAxioms

open Lean Elab Command Meta

run_cmd do
  let name := `Qleisli.QftGraph.check_fourier
  let .thmInfo info ← getConstInfo name | throwError "Expected a Lean theorem"
  let (proposition, parameters) ← liftTermElabM do
    let proposition := (← ppExpr info.type).pretty
    let parameters ← forallTelescope info.type fun args _ =>
      args.mapM fun arg => do
        let decl ← arg.fvarId!.getDecl
        pure s!"{decl.userName} : {(← ppExpr decl.type).pretty}"
    pure (proposition, parameters)
  let axioms ← collectAxioms name
  liftIO <| IO.println <| Json.compress <| Json.mkObj [
    ("theorem", toJson name.toString),
    ("proposition", toJson proposition),
    ("parameters", toJson parameters),
    ("axioms", toJson (axioms.map Name.toString))]
