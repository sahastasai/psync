import Schedule

/-!
# Statements on threads: interleaving micro-steps

`Schedule.lean` proves its theorems about interleavings of whole statements. Threads interleave
finer: while one chain is in the middle of a statement, another chain's statement runs. Here a
statement is *refined* by the micro-steps the machine runs for it, and the level theorem is
proved again at that grain: step 4 of the soundness argument in the Phase II design.

A list of micro-steps `ms` refines a statement `o` (`Refines`) when

* running them in order is running `o` (`runAll ms = o.run`), and
* each stays inside `o`'s footprint: it writes only what `o` writes, and reads only what `o`
  reads or writes. A statement may read back what it wrote a moment before (a temporary), so a
  micro-step's reads may include `o`'s writes.

`refines_independent`: micro-steps of two independent statements are independent. With that,
`micro_level_correct` is `level_correct` for the micro-steps: any interleaving of the chains'
micro-steps ends in the state of running the chains' statements one after another.

What this rests on is the footprint obligation (step 2 of the argument): a statement's declared
footprint must cover everything its micro-steps touch, temporaries included. Data-race freedom
(step 3) is what lets a thread's execution be modeled as some interleaving of micro-steps at all;
safe Rust gives that, and it is not modeled here.
-/

namespace Psync

variable {Loc Val : Type}

/-- The micro-steps `ms` refine the statement `o`: they run as `o` does, inside its footprint. -/
def Refines (ms : List (Op Loc Val)) (o : Op Loc Val) : Prop :=
  (∀ s, runAll ms s = o.run s) ∧
    ∀ x ∈ ms, (∀ l, x.R l → o.R l ∨ o.W l) ∧ (∀ l, x.W l → o.W l)

/-- $$a \mathrel{I} b \;\wedge\; x \in \mu(a) \;\wedge\; y \in \mu(b) \implies x \mathrel{I} y$$

**Micro-steps of independent statements are independent.** `x` writes only what `a` writes,
which `b` neither reads nor writes, so `y` neither reads nor writes it; `y` writes only what `b`
writes, which `a` neither reads nor writes, so `x` does not read it. -/
theorem refines_independent {a b : Op Loc Val} {ma mb : List (Op Loc Val)}
    (h : Independent a b) (ha : Refines ma a) (hb : Refines mb b) :
    ∀ x ∈ ma, ∀ y ∈ mb, Independent x y := by
  intro x hx y hy
  obtain ⟨hxr, hxw⟩ := ha.2 x hx
  obtain ⟨hyr, hyw⟩ := hb.2 y hy
  refine ⟨fun l hw => ⟨fun hr => ?_, fun hw' => ?_⟩, fun l hw hr => ?_⟩
  · rcases hyr l hr with hbr | hbw
    · exact (h.1 l (hxw l hw)).1 hbr
    · exact (h.1 l (hxw l hw)).2 hbw
  · exact (h.1 l (hxw l hw)).2 (hyw l hw')
  · rcases hxr l hr with har | haw
    · exact h.2 l (hyw l hw) har
    · exact (h.1 l haw).2 (hyw l hw)

/-- A chain as the machine runs it: each statement replaced by its micro-steps. -/
def microChain (μ : Op Loc Val → List (Op Loc Val)) (c : List (Op Loc Val)) : List (Op Loc Val) :=
  (c.map μ).flatten

/-- $$(\forall o \in c,\ \mu(o) \sqsubseteq o) \implies [\![ \mu(c) ]\!](s) = [\![ c ]\!](s)$$

A chain's micro-steps, in order, run as its statements do. -/
theorem runAll_microChain (μ : Op Loc Val → List (Op Loc Val)) (c : List (Op Loc Val))
    (h : ∀ o ∈ c, Refines (μ o) o) (s : State Loc Val) :
    runAll (microChain μ c) s = runAll c s := by
  induction c generalizing s with
  | nil => rfl
  | cons o c ih =>
    simp only [microChain, List.map_cons, List.flatten_cons] at ih ⊢
    rw [runAll_append, (h o (List.mem_cons_self ..)).1 s]
    exact ih (fun o' ho => h o' (List.mem_cons_of_mem _ ho)) _

/-- $$x \in \mu(c) \implies \exists o \in c,\ x \in \mu(o)$$ -/
theorem mem_microChain {μ : Op Loc Val → List (Op Loc Val)} {c : List (Op Loc Val)}
    {x : Op Loc Val} (h : x ∈ microChain μ c) : ∃ o ∈ c, x ∈ μ o := by
  simp only [microChain, List.mem_flatten, List.mem_map] at h
  obtain ⟨_, ⟨o, ho, rfl⟩, hx⟩ := h
  exact ⟨o, ho, hx⟩

/-- $$\mathrm{PairwiseInd}(cs) \implies \mathrm{PairwiseInd}(\mathrm{map}\ \mu\ cs)$$

Pairwise independent chains stay pairwise independent at the grain of micro-steps. -/
theorem pairwise_micro (μ : Op Loc Val → List (Op Loc Val)) :
    ∀ {cs : List (List (Op Loc Val))}, (∀ c ∈ cs, ∀ o ∈ c, Refines (μ o) o) →
      PairwiseIndependent cs → PairwiseIndependent (cs.map (microChain μ))
  | [], _, _ => trivial
  | c :: cs, hr, hp => by
    refine ⟨?_, pairwise_micro μ (fun c' hc => hr c' (List.mem_cons_of_mem _ hc)) hp.2⟩
    intro c' hc' x hx y hy
    obtain ⟨c'', hc'', rfl⟩ := List.mem_map.mp hc'
    obtain ⟨a, ha, hxa⟩ := mem_microChain hx
    obtain ⟨b, hb, hyb⟩ := mem_microChain hy
    exact refines_independent (hp.1 c'' hc'' a ha b hb)
      (hr c (List.mem_cons_self ..) a ha)
      (hr c'' (List.mem_cons_of_mem _ hc'') b hb) x hxa y hyb

/-- $$(\forall c \in cs,\ \forall o \in c,\ \mu(o) \sqsubseteq o) \implies [\![ \mathrm{flatten}(\mathrm{map}\ \mu\ cs) ]\!](s) = [\![ \mathrm{flatten}(cs) ]\!](s)$$

The chains' micro-steps, chain after chain, run as the chains' statements do. -/
theorem runAll_microChains (μ : Op Loc Val → List (Op Loc Val)) :
    ∀ (cs : List (List (Op Loc Val))), (∀ c ∈ cs, ∀ o ∈ c, Refines (μ o) o) →
      ∀ s, runAll (cs.map (microChain μ)).flatten s = runAll cs.flatten s
  | [], _, _ => rfl
  | c :: cs, hr, s => by
    simp only [List.map_cons, List.flatten_cons]
    rw [runAll_append, runAll_append, runAll_microChain μ c (hr c (List.mem_cons_self ..)),
      runAll_microChains μ cs (fun c' hc => hr c' (List.mem_cons_of_mem _ hc))]

/-- $$\mathrm{PairwiseInd}(cs) \;\wedge\; (\forall o,\ \mu(o) \sqsubseteq o) \;\wedge\; m \in \textstyle\Vert_{c \in cs}\, \mu(c) \implies [\![ m ]\!](s) = [\![ c_1 \mathbin{+\!\!+} \cdots \mathbin{+\!\!+} c_k ]\!](s)$$

**A level on threads.** The chains of a level are pairwise independent, and each statement runs
as micro-steps inside its footprint. Then any interleaving of all the chains' micro-steps, each
chain's own in order, ends in the state of running the chains' statements one after another. -/
theorem micro_level_correct (μ : Op Loc Val → List (Op Loc Val))
    {cs : List (List (Op Loc Val))} {m : List (Op Loc Val)}
    (hr : ∀ c ∈ cs, ∀ o ∈ c, Refines (μ o) o) (hp : PairwiseIndependent cs)
    (hm : InterleaveAll (cs.map (microChain μ)) m) (s : State Loc Val) :
    runAll m s = runAll cs.flatten s := by
  rw [level_correct (pairwise_micro μ hr hp) hm, runAll_microChains μ cs hr]


/-! ## The mutant -/

/-- `s` with location `l` set to `v`. -/
def upd (s : State Nat Nat) (l v : Nat) : State Nat Nat := fun k => if k = l then v else s k

/-- The step `dst := f(src)`: it reads `src` and writes `dst`. -/
def assign (dst src : Nat) (f : Nat → Nat) : Op Nat Nat where
  run s := upd s dst (f (s src))
  R l := l = src
  W l := l = dst
  frame s l h := by simp [upd, h]
  local_dep s s' h l hl := by subst hl; simp [upd, h src rfl]

/-- $$\exists\, a\,b\,\mu,\ a \mathrel{I} b \;\wedge\; [\![ \mu(a) ]\!] = \mathrm{run}_a \;\wedge\; m \in \mu(a) \parallel [b] \;\wedge\; [\![ m ]\!](0)(2) \ne [\![ a\, b ]\!](0)(2)$$

**Micro-steps must stay inside the footprint.** Statement `a` copies location 0, plus one, to
location 1, through a temporary: it bumps location 0, copies it, and puts it back. As a whole it
never changes location 0, so its footprint (reads 0, writes 1) leaves 0 out of its writes, and
`b`, which copies location 0 to location 2, is independent of it. Run on threads, `b` may read
location 0 while `a`'s temporary is in it, and the level ends differently. -/
theorem micro_needs_footprint :
    let a := assign 1 0 (· + 1)
    let b := assign 2 0 id
    let ma := [assign 0 0 (· + 1), assign 1 0 id, assign 0 0 (· - 1)]
    Independent a b ∧ (∀ s, runAll ma s = a.run s) ∧
      Interleave ma [b] [assign 0 0 (· + 1), b, assign 1 0 id, assign 0 0 (· - 1)] ∧
      runAll [assign 0 0 (· + 1), b, assign 1 0 id, assign 0 0 (· - 1)] (fun _ => 0) 2 ≠
        runAll [a, b] (fun _ => 0) 2 := by
  intro a b ma
  refine ⟨⟨fun l h => ⟨?_, ?_⟩, fun l h => ?_⟩, fun s => ?_, ?_, ?_⟩
  · simp only [a, b, assign] at h ⊢; omega
  · simp only [a, b, assign] at h ⊢; omega
  · simp only [a, b, assign] at h ⊢; omega
  · funext k
    simp only [ma, a, runAll, assign, upd]
    by_cases h0 : k = 0 <;> by_cases h1 : k = 1 <;> simp [h0, h1] <;> omega
  · exact Interleave.left (Interleave.right (Interleave.left (Interleave.left Interleave.nil)))
  · simp [a, b, runAll, assign, upd]

end Psync

/-! ## Axiom audit -/

#print axioms Psync.refines_independent
#print axioms Psync.micro_level_correct
#print axioms Psync.micro_needs_footprint
