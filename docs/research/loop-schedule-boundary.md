# Loop prefetch: schedule boundary and the depth-one proof obligation (#1534)

Status: **draft, unverified**. Written with file tools only, because /mnt/ssd was full and Bash
refused every command, so nothing below was compiled. Each claim carries its label (INQUIRY §4).
Next pass: move this note into psync `verify/` (or the book's `guide/loops.md` appendix), build
the Lean sketch in §4 through trs, and commit to branch `claude/psync-p3-loops-5`.

## 1. Two schedules, two premises

A loop runs items `0 … n-1`. Item `i` has a *prefix* `f i` (a read: a value computed from the
locations `R i`) and a *rest* `g i` (the body: it uses that value and writes only `W i`).
Let `s_i` be the state just before item `i`'s rest runs in the loop as written:
`s_0` is the start, and `s_{i+1} = g i (f i s_i) s_i`.

A rewrite is correct when every item's rest gets the same value that the loop as written would
compute at its use: `b i = f i s_i`. A rewrite fetches `b i` at some earlier state `s_k` (k ≤ i).
By `f_dep`, `f i s_k = f i s_i` holds whenever no rest between them, `g k … g (i-1)`, writes a
location in `R i` (`g_frame`). So:

> **Schedule rule (construal, made checkable by §3).** If a schedule fetches item `j`'s prefix
> at state `s_k`, it needs `W m ∩ R j = ∅` for every `k ≤ m < j`.

| Schedule | Where `read j` is issued | Premise it needs | Lean |
|---|---|---|---|
| psync today: **all at entry** (`#[psync::graph]` `for`, Loops.lean) | the start state, for every `j` | `∀ i < j < n, W i ∩ R j = ∅` (`Cfg.indep`, `hrp`) | `loop_prefetch_correct`, `prefetch_correct` (**proved**) |
| BRIEF: **depth one** | `s_{j-1}`, before `body (j-1)` | `∀ i, i + 1 < n → W i ∩ R (i+1) = ∅` (adjacent) | §4 (**open**) |
| depth `d` (generalization) | `s_{max(0, j-d)}` | `∀ i < j < n, j - i ≤ d → W i ∩ R j = ∅` | not stated |

Depth `d = 1` gives the BRIEF's adjacent premise; `d ≥ n - 1` gives `Cfg.indep`. The family is
indexed by how far ahead the read is issued, and the premise is the window of rests that run
between a read and its use (**construal**; §4 makes the `d = 1` case a theorem obligation).

## 2. Reconciling `adjacent_not_enough` with the Loops semantics

`verify/LoopAdjacent.lean` (#1529, commit e619c7d, **tested**: `lake build LoopAdjacent` ok,
axioms `[propext, Quot.sound]`) builds three items where item 0 writes location 0, item 2's
prefix reads location 0, and item 1 touches neither. The adjacent premise holds (`W 0 ∩ R 1 = ∅`,
`W 1 ∩ R 2 = ∅`), `Cfg.indep` fails (`W 0 ∩ R 2 ≠ ∅`), and the all-at-entry model's run differs
from the loop's run at location 3.

This does **not** contradict the BRIEF, and the BRIEF is not wrong; the two describe different
schedules:

* psync emits the **all-at-entry** schedule: every prefix runs in the prefix level
  (`join_all_bounded`) before any rest. Item 2's read happens at `s_0`, before item 0's rest
  writes location 0. Two rests lie between that read and its use, so the adjacent premise
  covers only one of them. The counterexample is exactly the `m = 0, j = 2` case of the
  §1 rule.
* The BRIEF's **depth-one** schedule would issue item 2's read at `s_1`, after item 0's rest.
  Only rest 1 lies between, and the adjacent premise covers it. On the same three items, the
  depth-one model's run should equal the loop's run (**estimated**; §4's `pipe_adjacent_ok`
  checks it).

So the counterexample marks the **schedule boundary**: the adjacent premise is sound for
depth one and unsound for all-at-entry. psync's macro checks `indep` (all later items), which
matches what it emits. Weakening the macro to the adjacent check would be unsound unless the
emitter also changes to a depth-one pipeline. **No emitter change is proposed here** (out of
scope for #1534).

## 3. The depth-one invariant

The BRIEF's invariant, "the prefetched value = the state's value at use", is made exact for
depth one as follows.

* **World**: `(s, b)`, where `s` is the program state and `b : Nat → B` is the buffer
  (as in `LoopLane.lane`).
* **Model step `i`** (psync's rewrite at depth one): issue `read (i+1)` on the current state,
  then run the body with the buffered value:
  `pipeStep i (s, b) = (g i (b i) s, b[i+1 ↦ f (i+1) s])`, for `i < n`; the identity otherwise.
* **Spec step `i`**: the loop as written, with the *same ghost buffer write*, so that model and
  spec act on one world type and differ only in where the body's value comes from:
  `pipeSpec i (s, b) = (g i (f i s) s, b[i+1 ↦ f (i+1) s])`.
  The ghost write never reaches `s`, so `.1` of the spec's run is the plain loop (§4,
  `pipeSpec_fst`).
* **Init**: the read before the loop: `b 0 = f 0 s`.
* **Inv `i` `(s, b)`**: `i < n → b i = f i s`. Only the *next* item's value must match.
  All-at-entry needs `∀ j ≥ i`; depth one needs only `j = i`, and that is why one adjacent
  pair suffices.
* **keep** (spec step `i` keeps Inv): after the step, `b (i+1) = f (i+1) s` and the state is
  `s' = g i (f i s) s`. We need `f (i+1) s = f (i+1) s'`. Apply `f_dep (i+1)`: for every `l` in
  `R (i+1)`, `s' l = s l` by `g_frame i`, because `l ∉ W i` by the adjacent premise.
  This is one use of `f_dep` and one of `g_frame`, the same shape as `LoopLane.lane.keep`.
* **step_ok**: under Inv, `b i = f i s`, so `pipeStep i = pipeSpec i` (rewrite one argument).
* **gen_ok**: `rfl` with `impl := model`, as in `LoopLane` (the same open P5 seam: no emitter
  produces this schedule yet).
* **Scope limit: the read past the end.** At `i = n - 1`, `pipeStep` still issues
  `read n`, i.e. it evaluates `f n s` for an item that does not exist, and buffers it in `b n`,
  which nothing uses. The model is sound because `f` is total and pure: the value is computed
  and dropped (`Inv n` is vacuous, since `n < n` is false). Hardware is not a total pure
  function: the read of item `n` can be an out-of-bounds address or a side-effecting port.
  A depth-one emitter must therefore either guard the issue, `if i + 1 < n then read (i+1)`,
  or prove that `f n` is safe to evaluate and discard. The guarded form changes only
  `b (i+1)` at `i = n - 1`, which no `Inv` or `step_ok` reads, so the same proof should carry
  over (**construal**, not built; would be a one-line `pipeStepG` variant plus `step_ok`).

## 4. Proof seam: Lean sketch (draft, not compiled)

**Superseded by `verify/LoopPipe.lean`** (second infra-blocked pass, still not compiled).
That file was checked by reading against `Family.lean`'s `LaneInv` fields (`init_inv c w`, `keep c i v`,
`step_ok c i v`, `gen_ok c i v`) and `LoopLane.lean`. Changes from the sketch below:
- a local `upd`/`upd_self` replaces `Function.update` (Mathlib), and the step functions take
  `(n f g)` like `specStep`/`modelStep`, so the mutants need no `PCfg`;
- `pipeSpec_fst` is proved by induction (no `sorry`), for any buffer `b`;
- `pipe_correct` uses a term-mode `family_inv` instead of `rw` through the lane projection;
- it adds `adjCfg`, `pipe_adjacent_ok` and `pipe_needs_adj`.
Expected values, computed by hand: at location 3 the pipe and the loop both give 1, while
all-at-entry gives 0; for `mf`/`mg` at location 2 the pipe gives 0 and the loop gives 1.

Added as `verify/LoopPipe.lean` (commit 4820b8a), importing `LoopLane.lean`. Names follow `LoopLane.lean`.
`Function.update` needs `DecidableEq Nat` only. The `LaneInv` field names and argument order
must be checked against `Family.lean` before building; the order below copies `LoopLane.lane`.

```lean
import LoopLane

namespace PsyncLoop.Pipe
open PsyncLoop

/-- A loop accepted for the depth-one pipeline: only adjacent items are checked. -/
structure PCfg (Loc Val B : Type) where
  n : Nat
  f : Nat → (Loc → Val) → B
  R : Nat → Loc → Prop
  f_dep : ∀ i s s', (∀ l, R i l → s l = s' l) → f i s = f i s'
  g : Nat → B → (Loc → Val) → (Loc → Val)
  W : Nat → Loc → Prop
  g_frame : ∀ i v s l, ¬ W i l → g i v s l = s l
  adj : ∀ i, i + 1 < n → ∀ l, W i l → ¬ R (i + 1) l

variable {Loc Val B : Type}

def pipeStep (c : PCfg Loc Val B) (i : Nat) (w : (Loc → Val) × (Nat → B)) :=
  if i < c.n then (c.g i (w.2 i) w.1, Function.update w.2 (i + 1) (c.f (i + 1) w.1)) else w

def pipeSpec (c : PCfg Loc Val B) (i : Nat) (w : (Loc → Val) × (Nat → B)) :=
  if i < c.n then (c.g i (c.f i w.1) w.1, Function.update w.2 (i + 1) (c.f (i + 1) w.1)) else w

def pipeLane (Loc Val B : Type) : LaneInv where
  Config := PCfg Loc Val B
  World _ := (Loc → Val) × (Nat → B)
  spec := pipeSpec
  model := pipeStep
  impl := pipeStep
  Init c w := 0 < c.n → w.2 0 = c.f 0 w.1
  Inv c i w := i < c.n → w.2 i = c.f i w.1
  init_inv _ _ h := h
  keep c i w h hi := by
    -- hi : i + 1 < c.n.  Goal: (update b (i+1) (f (i+1) s)) (i+1) = f (i+1) (g i (f i s) s)
    simp only [pipeSpec, if_pos (Nat.lt_of_succ_lt hi), Function.update_self]
    exact c.f_dep (i + 1) _ _ fun l hr =>
      (c.g_frame i _ w.1 l fun hw => c.adj i hi l hw hr).symm
  step_ok c i w h := by
    simp only [pipeSpec, pipeStep]; split
    · rename_i hi; rw [h hi]
    · rfl
  gen_ok _ _ _ _ := rfl

/-- The ghost buffer never reaches the state: the spec's `.1` is the plain loop. -/
theorem pipeSpec_fst (c : PCfg Loc Val B) (k : Nat) (w : (Loc → Val) × (Nat → B)) :
    (run (pipeSpec c) k w).1 = (run (specStep c.n c.f c.g) k (w.1, fun _ => w.2 0)).1 := by
  sorry -- induction k; both steps compute `g i (f i s) s` on `.1`

/-- Depth one: from the pre-loop read, the pipelined loop's state is the loop's state. -/
theorem pipe_correct (c : PCfg Loc Val B) (k : Nat) (w) (h : 0 < c.n → w.2 0 = c.f 0 w.1) :
    (run (pipeStep c) k w).1 = (run (specStep c.n c.f c.g) k (w.1, fun _ => w.2 0)).1 := by
  rw [family_inv (pipeLane Loc Val B) c k w h, pipeSpec_fst]

end PsyncLoop.Pipe
```

The `sorry` and the `family_inv` call shape are the open seam; the build must report axioms
without `sorryAx` before anything here is called proved. Remove the `sorry` placeholder
before committing (memory rule: never leave a vacuous gate).

**Checks the build must include** (the BRIEF's "mutant first" discipline):
1. `pipe_adjacent_ok`: the `LoopAdjacent` items (`aR`, `aW`, `af`, `ag`, n = 3) as a `PCfg`;
   the depth-one run equals the loop at location 3, the same location where all-at-entry
   differs. This shows the boundary on one input: the same loop is sound at depth one and
   unsound at entry.
2. `pipe_needs_adj`: `LoopLane`'s `mf`/`mg` (item 0 writes the total, item 1 reads it) fails
   `adj` and the depth-one run differs from the loop. This shows the adjacent premise is needed.

## 5. Open questions (not on the board)

* **Exits as speculation (BRIEF's "then").** Depth one with a runtime guard, "after body `i`,
  if `W i ∩ R (i+1) ≠ ∅` at run time, discard `b (i+1)` and re-read", is a speculation whose
  guard is a recheck. It would fit `Exits.lean` as the exit edge (**construal**, untested).
* **Depth `d` in one theorem.** Inv `i`: `∀ j, i ≤ j < min n (i + d) → b j = f j s`; keep
  needs the windowed premise from §1. Depth one and all-at-entry would both be corollaries,
  replacing `loop_prefetch_correct`'s premise only up to the `d = n - 1` case (**estimated**).
* **Emitter.** Only all-at-entry is emitted. A depth-one emitter would be a psync design change
  for Vyasa (hub coordination), not part of this activity.
