/-!
# Snapshot reads and a guarded moment refine the sequential program in a shared world

`Shared.lean` shows that overlapping calls on a shared service is observable. This file proves the
remedy (option B): run the region against a **snapshot** `s₀` (the service's version at the
region's start), with its own writes kept in a **buffer** that its later reads see (read your own
writes: a read after our write is at a version that includes it). At the **moment**, check
atomically that every key the region read still has the version it was read at, and commit the
buffer. Other clients may write anything in between: `s₁` is the store at the moment.

**Theorem** (`guarded_refines`): if the guard holds, every read returned what it would have
returned, and the store ends as it would, had the whole region run **atomically at the moment**,
on `s₁`. Running atomically at one point is one interleaving of the sequential program with the
other clients, so the run refines it. If the guard fails, nothing was written (`commit` is not
called), and psync replays the region sequentially.

Premise (`versions_determine`): a key's version changes on every write to it, so an unchanged
version means an unchanged value. That is the service's semantics (etcd `mod_revision`, a
Kubernetes `resourceVersion`, a DynamoDB version attribute), stated per service in its spec. The
guard must be atomic with the commit (etcd `Txn`, DynamoDB `TransactWriteItems`).

    lake build PsyncVerify
-/

namespace PsyncSnapshot

/-- A call: read a key, or write a key with a value computed from the values read so far. -/
inductive Call | get (k : Nat) | put (k : Nat) (f : List Nat → Nat)

/-- The region's buffered writes, newest first. -/
abbrev Buf := List (Nat × Nat)

/-- What a read sees: the region's own latest write to the key, else the base store. -/
def view (base : Nat → Nat) : Buf → Nat → Nat
  | [], k => base k
  | (k', v) :: b, k => if k = k' then v else view base b k

/-- Run the region against `base`, writes buffered: the values read (in order), the keys read,
and the buffer. -/
def exec (base : Nat → Nat) : List Call → List Nat → Buf → List Nat × List Nat × Buf
  | [], rs, b => (rs, [], b)
  | .get k :: cs, rs, b =>
    let r := exec base cs (rs ++ [view base b k]) b
    (r.1, k :: r.2.1, r.2.2)
  | .put k f :: cs, rs, b => exec base cs rs ((k, f rs) :: b)

/-- The store after committing the buffer. -/
def commit (base : Nat → Nat) (b : Buf) : Nat → Nat := view base b

/-- Bases that agree on `k` give the same view of `k`, whatever the buffer. -/
theorem view_agree (s₀ s₁ : Nat → Nat) (k : Nat) (hk : s₀ k = s₁ k) :
    ∀ b : Buf, view s₀ b k = view s₁ b k
  | [] => hk
  | (k', v) :: b => by
    by_cases hkk : k = k'
    · simp only [view, if_pos hkk]
    · simp only [view, if_neg hkk]; exact view_agree s₀ s₁ k hk b

/-- **Agreement on what was read is enough**: two bases that agree on every key the region reads
give the same run. -/
theorem exec_agree (s₀ s₁ : Nat → Nat) :
    ∀ (cs : List Call) (rs : List Nat) (b : Buf),
      (∀ k ∈ (exec s₀ cs rs b).2.1, s₀ k = s₁ k) → exec s₀ cs rs b = exec s₁ cs rs b
  | [], _, _, _ => rfl
  | .put k f :: cs, rs, b, h => exec_agree s₀ s₁ cs rs ((k, f rs) :: b) h
  | .get k :: cs, rs, b, h => by
    have hv := view_agree s₀ s₁ k (h k (List.mem_cons_self ..)) b
    simp only [exec] at h ⊢
    rw [hv] at h ⊢
    rw [exec_agree s₀ s₁ cs _ b (fun k' hk' => h k' (List.mem_cons_of_mem _ hk'))]

/-- $$\mathrm{guard} \implies \mathrm{exec}_{s_0}(cs) = \mathrm{exec}_{s_1}(cs) \wedge
\mathrm{commit}(s_1, \mathrm{buf}_{s_0}) = \mathrm{commit}(s_1, \mathrm{buf}_{s_1})$$

**Snapshot reads with a guarded moment refine the sequential program.** `ver₀`/`ver₁` are the
versions at the snapshot and at the moment; the guard checks, for every key read, that its version
is unchanged. Then the reads are those of the region run atomically on `s₁`, and the committed
store is the store that run leaves. -/
theorem guarded_refines (s₀ s₁ ver₀ ver₁ : Nat → Nat)
    (versions_determine : ∀ k, ver₁ k = ver₀ k → s₁ k = s₀ k)
    (cs : List Call)
    (guard : ∀ k ∈ (exec s₀ cs [] []).2.1, ver₁ k = ver₀ k) :
    (exec s₀ cs [] []).1 = (exec s₁ cs [] []).1 ∧
      commit s₁ (exec s₀ cs [] []).2.2 = commit s₁ (exec s₁ cs [] []).2.2 := by
  have h := exec_agree s₀ s₁ cs [] [] (fun k hk => (versions_determine k (guard k hk)).symm)
  rw [h]
  exact ⟨rfl, rfl⟩

/-! ## The guard is needed

Without it, another client's write between the snapshot and the moment is lost: the region read
the old value, computed from it, and committed over the new one (a lost update). -/

/-- Read key 0 and write it back plus one: an increment. -/
def incr : List Call := [.get 0, .put 0 (fun rs => rs.headD 0 + 1)]

/-- $$\mathrm{commit}(s_1, \mathrm{buf}_{s_0}) \ne \mathrm{commit}(s_1, \mathrm{buf}_{s_1})$$ for an
increment whose key another client moved from 0 to 5: the unguarded commit writes 1, the atomic
run writes 6. -/
theorem unguarded_loses_update :
    commit (fun _ => 5) (exec (fun _ => 0) incr [] []).2.2 0 ≠
      commit (fun _ => 5) (exec (fun _ => 5) incr [] []).2.2 0 := by decide

end PsyncSnapshot
