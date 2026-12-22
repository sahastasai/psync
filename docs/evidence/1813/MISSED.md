# Missed: ambiguous fixture edit

**Tested:** owned-r1 exited101 before fixture generation: the identity replacement
matched both function and native expectation. The unique-edit guard rejected it.
**Assumption:** four-space indentation uniquely identified the function statement;
it also matched a suffix within longer indentation. **Question:** does the edit
anchor a whole source line? Added the preceding newline to both identity edits.
No formal result was obtained by owned-r1; preserve its failed receipt.

# Missed: generic compiler footer is not the obligation

**Tested:** the independent audit initially rejected the expected identity-negation
receipt because Prusti emits a generic `could not compile` footer after a semantic
verification error. **Assumption:** that footer always signals a compile failure
before verification. **Question:** which exact diagnostic precedes the footer?
The audit now requires the intended Prusti obligation, exit code and crate check,
and rejects internal/invalid-specification diagnostics; corrupted-code and
wrong-obligation controls remain mandatory. No formal result changed.
