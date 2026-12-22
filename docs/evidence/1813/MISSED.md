# Missed: ambiguous fixture edit

**Tested:** owned-r1 exited101 before fixture generation: the identity replacement
matched both function and native expectation. The unique-edit guard rejected it.
**Assumption:** four-space indentation uniquely identified the function statement;
it also matched a suffix within longer indentation. **Question:** does the edit
anchor a whole source line? Added the preceding newline to both identity edits.
No formal result was obtained by owned-r1; preserve its failed receipt.
