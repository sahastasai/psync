# Summary

[Introduction](./introduction.md)
[The literature, mapped](./literature.md)
[Getting started](./getting-started.md)
[Project: concurrency by hand](./by-hand.md)
[Playground](./playground.md)
[What psync promises, and what it proves](./promise.md)

# Guide

- [Basic concepts](./guide/concepts.md)
- [Loops](./guide/loops.md)
- [Early exits and errors](./guide/exits.md)
- [Hints](./guide/hints.md)
- [Resource specs](./guide/specs.md)
- [Reading the report](./guide/explain.md)
- [Comparing builds](./guide/comparing.md)
- [Predicting the speedup](./guide/predicting.md)
- [Patterns and pitfalls](./guide/patterns.md)
- [The executor](./guide/executor.md)

# Foundations: compilers from zero

- [The map](./foundations/index.md)
- [Tokens](./foundations/tokens.md)
- [Syntax trees](./foundations/syntax-trees.md)
- [Procedural macros](./foundations/macros.md)
- [Inside rustc: HIR, THIR, MIR](./foundations/rustc.md)
- [Dependencies and dataflow](./foundations/dataflow.md)
- [Effects and summaries](./foundations/effects.md)
- [Dynamic dispatch and class hierarchies](./foundations/dispatch.md)
- [Proofs](./foundations/proofs.md)

# How psync works

- [The pipeline](./internals/overview.md)
- [Classifying statements](./internals/classification.md)
- [Reads and writes from tokens](./internals/access.md)
- [Exposing hidden awaits](./internals/hoisting.md)
- [The graph and the schedule](./internals/schedule.md)
- [Generated code](./internals/codegen.md)
- [Loop rewriting](./internals/loops.md)
- [Runtime support](./internals/runtime.md)
- [Project: the compiler by hand](./internals/by-hand.md)
- [From MIR to summaries across crates](./internals/compiler.md)
- [What is checked, what is assumed](./internals/soundness.md)

# Safety

- [The shared world: other clients](./safety/shared-world.md)
- [Side effects: files, network and processes](./safety/effects.md)
- [Checking rewrites: `cargo psync check`](./safety/check.md)
- [Scheduling with compiler facts: `cargo psync build`](./safety/facts.md)
- [What psync guarantees about the outside world](./safety/world.md)
- [Certified schedules](./safety/certificates.md)
- [What we proved](./safety/proved.md)
- [Roadmap: beyond tokens](./safety/roadmap.md)

# Phase II: synchronous code

- [Synchronous code](./phase2/using.md)
- [Design](./phase2/design.md)
- [The audit: where it helps](./phase2/audit.md)

# Case studies

- [Sixteen real-world shapes](./case-studies/graph-suite.md)
- [kube-rs and DataFusion](./case-studies/kube-datafusion.md)

# Prior work and novelty

- [What is new, and what is not](./novelty.md)

# Contributing

- [A tour of the repository](./contributing/index.md)
- [Adding an effect rule](./contributing/effect-rule.md)
- [Adding a hint](./contributing/hints.md)
- [Adding a check](./contributing/check.md)
- [Adding a test](./contributing/tests.md)

# Reference

- [Attributes and hints](./reference/attributes.md)
- [Names psync knows](./reference/names.md)
- [API reference (Rustdoc)](./reference/api.md)
- [Environment variables and tools](./reference/tools.md)
- [Glossary](./reference/glossary.md)
- [Related work: dependence and diagnosis](./reference/related.md)
