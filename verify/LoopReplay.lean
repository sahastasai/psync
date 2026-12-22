import LoopPoll
import LoopLane

/-!
# LoopReplay: `opLane`'s `Init` from `poll`'s result vector

`prefetched_init` derives `Fresh c 0` from the abstract prefix level. Here it comes from the
runtime side instead: `JoinAllBounded::poll` runs prefix `j` against the snapshot `s0`
(`f j = (p j).run s0`), `LoopPoll.poll_final` puts those values in input order, and the
synchronous replay writes slot `k`'s values over `p k`'s write set, for `k = 0, 1, …`.
If the prefixes are pairwise independent and none reads what it writes, the replayed state
is `runAll (upTo p n) s0` and every prefetch is fresh.

Scope: `poll` is still the hand model of `LoopPoll` (a construal of `src/graph_rt.rs`), and the
replay is stated as a relation (`Overlay`), not translated from Rust. Panics are out of scope.
-/

namespace PsyncLoop
open Psync LoopSlots LoopPoll

variable {Loc Val : Type}

/-- One replay step: `t` is `s` with `o`'s write set overwritten by the slot value `v`. -/
def Overlay (o : Op Loc Val) (v s t : State Loc Val) : Prop :=
  (∀ l, o.W l → t l = v l) ∧ (∀ l, ¬ o.W l → t l = s l)

/-- A location no prefix below `k` writes still holds its snapshot value. -/
theorem upTo_unwritten (p : Nat → Op Loc Val) (s0 : State Loc Val) (l : Loc) :
    ∀ k, (∀ i, i < k → ¬ (p i).W l) → runAll (upTo p k) s0 l = s0 l
  | 0, _ => rfl
  | k + 1, h => by
    simp only [upTo, runAll_append, runAll]
    rw [(p k).frame _ l (h k (Nat.lt_succ_self k))]
    exact upTo_unwritten p s0 l k (fun i hi => h i (Nat.lt_succ_of_lt hi))

/-- $$u_{k+1} = u_k[W_k := p_k(s_0)] \implies u_n = [\![ p_0,\dots,p_{n-1} ]\!](s_0)$$

Replaying the snapshot results in index order is running the prefixes in order. -/
theorem replay_eq (p : Nat → Op Loc Val) (n : Nat)
    (hpp : ∀ i j, i < j → j < n → Independent (p i) (p j))
    (s0 : State Loc Val) (u : Nat → State Loc Val) (hu0 : u 0 = s0)
    (hrep : ∀ k, k < n → Overlay (p k) ((p k).run s0) (u k) (u (k + 1))) :
    ∀ k, k ≤ n → u k = runAll (upTo p k) s0
  | 0, _ => hu0
  | k + 1, hk => by
    have ih := replay_eq p n hpp s0 u hu0 hrep k (Nat.le_of_succ_le hk)
    have ⟨hw, hn⟩ := hrep k hk
    simp only [upTo, runAll_append, runAll]
    funext l
    by_cases hW : (p k).W l
    · rw [hw l hW, ← ih]
      refine (p k).local_dep s0 _ (fun l' hr => ?_) l hW
      rw [ih]; exact (upTo_unwritten p s0 l' k (fun i hi hwi => (hpp i k hi hk).1 l' hwi |>.1 hr)).symm
    · rw [hn l hW, ih, (p k).frame _ l hW]

/-- Every prefix has already run in `runAll (upTo p k) s0`: running `p j`, `j < k`, again is a
no-op (the `key` step of `prefetched_init`). -/
theorem upTo_fresh (p : Nat → Op Loc Val) (n : Nat)
    (hpp : ∀ i j, i < j → j < n → Independent (p i) (p j))
    (hfresh : ∀ j, j < n → ∀ l, (p j).W l → ¬ (p j).R l) (s0 : State Loc Val) :
    ∀ k, k ≤ n → ∀ j, j < k → (p j).run (runAll (upTo p k) s0) = runAll (upTo p k) s0
  | 0, _, j, hj => absurd hj (Nat.not_lt_zero j)
  | k + 1, hk, j, hj => by
    simp only [upTo, runAll_append, runAll]
    rcases Nat.lt_succ_iff_lt_or_eq.mp hj with hj | rfl
    · rw [← commute (p j) (p k) (hpp j k hj hk),
        upTo_fresh p n hpp hfresh s0 k (Nat.le_of_succ_le hk) j hj]
    · exact op_idem _ (hfresh j hk) _

/-- $$\mathrm{poll}(\mathrm{range}\,n,\ j \mapsto p_j(s_0)) \leadsto t,\ \mathrm{replay}(t) = u
\implies \mathrm{Fresh}_0(u_n)$$

**`opLane`'s `Init` from the runtime's result vector.** The slots `poll` leaves are replayed in
index order; the state after the replay satisfies the lane's `Init`. -/
theorem poll_init (c : OpCfg Loc Val)
    (hpp : ∀ i j, i < j → j < c.n → Independent (c.p i) (c.p j))
    (hfresh : ∀ j, j < c.n → ∀ l, (c.p j).W l → ¬ (c.p j).R l)
    (s0 : State Loc Val) {t : RSt Nat (State Loc Val)}
    (h : PollSteps (List.range c.n) (fun j => (c.p j).run s0) ⟨St.init, 0⟩ t)
    (hexh : (List.range c.n)[t.consumed]? = none) (hidle : t.st.active = [])
    (u : Nat → State Loc Val) (hu0 : u 0 = s0)
    (hrep : ∀ k v, k < c.n → t.st.results[k]? = some (some v) →
      Overlay (c.p k) v (u k) (u (k + 1))) :
    Fresh c 0 (u c.n) := by
  have hres := poll_final h hexh hidle
  have hrep' : ∀ k, k < c.n → Overlay (c.p k) ((c.p k).run s0) (u k) (u (k + 1)) :=
    fun k hk => hrep k _ hk (by simp [hres, hk])
  rw [replay_eq c.p c.n hpp s0 u hu0 hrep' c.n (Nat.le_refl _)]
  intro j _ hj
  exact upTo_fresh c.p c.n hpp hfresh s0 c.n (Nat.le_refl _) j hj

/-! ## Mutant: without independence the replay is not the sequential run

Two prefixes on `Nat → Nat`: `p 0` writes location 0, `p 1` reads location 0 and writes 1.
Replaying snapshot results gives `u 2 1 = s0 0 + 1`, the sequential run gives `s0 0 + 2`, so the
conclusion of `replay_eq` fails when its independence premise is dropped. -/

def mp : Nat → Op Nat Nat
  | 0 => ⟨fun s l => if l = 0 then s 0 + 1 else s l, (· = 0), (· = 0),
      fun _ l h => by simp [h], fun s s' h l hw => by simp [hw, h 0 rfl]⟩
  | _ => ⟨fun s l => if l = 1 then s 0 + 1 else s l, (· = 0), (· = 1),
      fun _ l h => by simp [h], fun s s' h l hw => by simp [hw, h 0 rfl]⟩

theorem replay_needs_indep :
    ¬ ∀ (u : Nat → State Nat Nat), u 0 = (fun _ => 0) →
      (∀ k, k < 2 → Overlay (mp k) ((mp k).run (fun _ => 0)) (u k) (u (k + 1))) →
      u 2 = runAll (upTo mp 2) (fun _ => 0) := by
  intro hall
  let u : Nat → State Nat Nat := fun k l => if k = 0 then 0 else if l ≤ k - 1 then 1 else 0
  have := congrFun (hall u rfl (by
    intro k hk
    rcases Nat.lt_succ_iff_lt_or_eq.mp hk with hk | rfl
    · rw [Nat.lt_one_iff.mp hk]
      refine ⟨fun l hw => ?_, fun l hw => ?_⟩
      · simp only [mp] at hw ⊢; simp [u, hw]
      · simp only [mp] at hw ⊢; simp [u]; omega
    · refine ⟨fun l hw => ?_, fun l hw => ?_⟩
      · simp only [mp] at hw ⊢; simp [u, hw]
      · simp only [mp] at hw ⊢; rcases l with _ | _ | l <;> simp_all [u])) 1
  simp [u, upTo, runAll, mp] at this

end PsyncLoop

#print axioms PsyncLoop.replay_eq
#print axioms PsyncLoop.poll_init
#print axioms PsyncLoop.replay_needs_indep
