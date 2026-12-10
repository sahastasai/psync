import World

/-!
# psync's conflict rule is sound, given four facts about each resource

`World.lean` proves the schedule correct relative to any commutativity specification that is
`Sound` for the server. `Specs.lean` proves such specifications for models of HTTP, S3 and
Kubernetes. This file closes the link between the two: the rule the macro actually runs
(`effects::conflict` in `psync-graph/src/effects/mod.rs`) only lets two effects overlap when they
commute. It needs four facts, each about a single kind of resource, and nothing about the program:

1. `reads_pure`: an effect that does not write leaves the state unchanged.
2. `domains_apart`: effects on two different known resources commute.
3. `keys_apart`: on one resource, effects on two different known keys commute, unless both are
   ordered (a list push and a stream append on different keys may still be ordered).
4. `declared`: two calls of one method that a spec marks `commutes` commute.

Facts 2 and 3 are what `Specs.lean` proves for its servers (requests whose targets are apart
commute). Fact 4 is the user's or the crate's spec.

**Fact 1 is the gap, and nothing proves it.** It says every effect psync marks as a read really
changes nothing at the server. Where that mark comes from decides how far to trust it:

* *A spec* (shipped for HTTP, S3, Redis; `psync.toml`; `#[psync::spec]`): trusted as written.
  The shipped Redis table is checked against the server's own `COMMAND` flags in CI
  (`scripts/check-redis-table.py`, pinned Redis). That check found 55 errors on 2026-11-28. HTTP
  and S3 rest on the RFC and on `Specs.lean`'s models, not on a running server. A `read` flag
  is still a claim about the server's *data*: a `GET` that bumps a rate-limit counter breaks
  fact 1, and no client-side tool can see that (`World.lean`).
* *A compiler fact* (`cargo psync check`): what the callee's body does, as far as it is visible.
* *A name's verb* (`get_user` reads): still a fact by default (`guess = verbs`), and fact 1
  then rests on the name. `unclassified_write_breaks_it` shows that is enough to be wrong.
  `guess = none` (the planned default, once specs cover the benchmarks) makes the verb only a
  suggestion.
* *No verb at all* (`client.request(r)`): since 2026-11-28 an ordered write to anything, which
  satisfies fact 1 vacuously. Before, it was taken as a read; `#[psync::graph(guess)]` still
  does that, with a warning at every build.
-/

namespace PsyncConflict

open PsyncWorld

/-- One effect of a statement, as `effects::Effect` records it. -/
structure Eff where
  dom : Option Nat
  writes : Bool
  ordered : Bool
  target : Option Nat
  commutes : Bool
  op : Nat
  deriving DecidableEq

/-- `Domain::may_alias`: unknown domains may be any domain. -/
def domAlias : Option Nat → Option Nat → Bool
  | some a, some b => a == b
  | _, _ => true

/-- `Target::may_alias` for literal keys: an unknown target may be any key. -/
def tgtAlias : Option Nat → Option Nat → Bool
  | some a, some b => a == b
  | _, _ => true

/-- `effects::conflict`, clause by clause, as a decision. -/
def conflict (a b : Eff) : Bool :=
  if !(a.writes || b.writes) || !domAlias a.dom b.dom then false
  else if a.commutes && b.commutes && a.op == b.op then false
  else if !(a.ordered && b.ordered) && a.dom.isSome && b.dom.isSome &&
      !tgtAlias a.target b.target then false
  else true

variable {Rsp σ : Type}

/-- The four facts about the resources behind a set of effects. -/
structure Facts (step : Server Eff Rsp σ) : Prop where
  reads_pure : ∀ e s, e.writes = false → (step e s).1 = s
  domains_apart : ∀ a b d₁ d₂, a.dom = some d₁ → b.dom = some d₂ → d₁ ≠ d₂ → Commutes step a b
  keys_apart : ∀ a b d k₁ k₂, a.dom = some d → b.dom = some d → a.target = some k₁ →
    b.target = some k₂ → k₁ ≠ k₂ → ¬(a.ordered = true ∧ b.ordered = true) → Commutes step a b
  declared : ∀ a b, a.commutes = true → b.commutes = true → a.op = b.op → Commutes step a b

/-- Two reads commute, from `reads_pure` alone. -/
theorem reads_commute {step : Server Eff Rsp σ} (h : Facts step) {a b : Eff}
    (ha : a.writes = false) (hb : b.writes = false) : Commutes step a b := by
  intro s
  have hpa := h.reads_pure a
  have hpb := h.reads_pure b
  refine ⟨?_, ?_, ?_⟩
  · rw [hpa s ha, hpb s hb, hpa s ha]
  · rw [hpb s hb]
  · rw [hpa s ha]

/-- **The conflict rule is sound**: if psync finds no conflict, the two effects commute.
$$\mathrm{Facts}(\mathit{step}) \wedge \neg\mathrm{conflict}(a,b) \implies \mathrm{Commutes}_{\mathit{step}}(a,b)$$ -/
theorem conflict_sound {step : Server Eff Rsp σ} (h : Facts step) (a b : Eff)
    (hc : conflict a b = false) : Commutes step a b := by
  unfold conflict at hc
  by_cases h1 : (!(a.writes || b.writes) || !domAlias a.dom b.dom) = true
  · -- no writes, or two known, different domains
    simp only [Bool.or_eq_true, Bool.not_eq_true'] at h1
    rcases h1 with hw | hd
    · simp only [Bool.or_eq_false_iff] at hw
      exact reads_commute h hw.1 hw.2
    · cases hda : a.dom with
      | none => simp [hda, domAlias] at hd
      | some d₁ =>
        cases hdb : b.dom with
        | none => simp [hda, hdb, domAlias] at hd
        | some d₂ =>
          simp only [hda, hdb, domAlias, beq_eq_false_iff_ne] at hd
          exact h.domains_apart a b d₁ d₂ hda hdb hd
  · rw [if_neg h1] at hc
    by_cases h2 : (a.commutes && b.commutes && a.op == b.op) = true
    · simp only [Bool.and_eq_true, beq_iff_eq] at h2
      exact h.declared a b h2.1.1 h2.1.2 h2.2
    · rw [if_neg h2] at hc
      by_cases h3 : (!(a.ordered && b.ordered) && a.dom.isSome && b.dom.isSome &&
          !tgtAlias a.target b.target) = true
      · simp only [Bool.and_eq_true, Bool.not_eq_true', Bool.and_eq_false_iff] at h3
        obtain ⟨⟨⟨hord, hsa⟩, hsb⟩, ht⟩ := h3
        cases hda : a.dom with
        | none => simp [hda] at hsa
        | some d₁ =>
          cases hdb : b.dom with
          | none => simp [hdb] at hsb
          | some d₂ =>
            by_cases hd : d₁ = d₂
            · subst hd
              cases hta : a.target with
              | none => simp [hta, tgtAlias] at ht
              | some k₁ =>
                cases htb : b.target with
                | none => simp [hta, htb, tgtAlias] at ht
                | some k₂ =>
                  simp only [hta, htb, tgtAlias, beq_eq_false_iff_ne] at ht
                  refine h.keys_apart a b d₁ k₁ k₂ hda hdb hta htb ht ?_
                  rintro ⟨h₁, h₂⟩
                  simp [h₁, h₂] at hord
            · exact h.domains_apart a b d₁ d₂ hda hdb hd
      · rw [if_neg h3] at hc
        exact absurd hc (by simp)

/-- Each fact is needed. Without `reads_pure`, the rule is wrong for a read that writes: a server
where a "read" increments a counter, and the rule lets two of them overlap. -/
def counter : Server Eff Nat Nat := fun _ s => (s + 1, s)

/-- $$\neg\,\mathrm{conflict}(r, r) \wedge \neg\,\mathrm{Commutes}_{\mathrm{counter}}(r, r)$$ for a
"read" `r` that the counter server treats as a write. -/
theorem unclassified_write_breaks_it :
    let r : Eff := ⟨some 0, false, false, none, false, 0⟩
    conflict r r = false ∧ ¬ Commutes counter r r := by
  refine ⟨by decide, ?_⟩
  intro hc
  have := (hc 0).2.1
  simp [counter] at this

end PsyncConflict
