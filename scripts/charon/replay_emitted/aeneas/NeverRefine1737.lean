/- #1737: the only changed V1 arm has no possible input. This is an Aeneas-model
lemma, not a proof of Rust extraction or of the failed V0 translation. -/
namespace replay_sync1737
open Aeneas Aeneas.Std Result Error

/-- The translated no-std resume has no callable argument. -/
theorem resume_unreachable (p : Never) : False := by
  nomatch p

/-- Calling resume then eliminating its return equals the V1 panic arm, on Never. -/
theorem resume_arm_eq_inline {A : Type} (p : Never) :
    (do let q ← rt.resume p; nomatch q : Result A) = fail panic := by
  nomatch p

/-- Replacing any handler of an empty Err arm preserves the whole match,
including its Ok branch. No well-formed decoder hypothesis is needed. -/
theorem empty_arm_congr {A B : Type} (item : core.result.Result A Never)
    (good : A → Result B) (left right : Never → Result B) :
    (match item with | .Ok v => good v | .Err p => left p) =
    (match item with | .Ok v => good v | .Err p => right p) := by
  cases item with
  | Ok v => rfl
  | Err p => nomatch p

/-- The resume/inline choice can be replaced in any surrounding Lean context,
so subsequent rest/exit/vector operations are not an extra premise of this step. -/
theorem resume_context_congr {A B C : Type} (item : core.result.Result A Never)
    (good : A → Result B) (context : Result B → C) :
    context (match item with
      | .Ok v => good v
      | .Err p => do let q ← rt.resume p; nomatch q) =
    context (match item with
      | .Ok v => good v
      | .Err _ => fail panic) := by
  exact congrArg context (empty_arm_congr item good _ _)

end replay_sync1737
