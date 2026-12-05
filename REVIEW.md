# Review rules (bosun reviewers)

`bosun review-pack` hands this file to every independent reviewer. These rules come on top of the gate contract.

## Mainfix claims

A PR labelled `bosun:kind/mainfix` may merge while main is red (an open `bosun:main-red` issue). The author can apply that label, so the reviewer checks that the claim is true:

- Look up the open `bosun:main-red` issue and the failing main run it links. Find the failing job, step and error.
- The PR must fix that failure, or be an exact revert from `bosun revert`, and do nothing else. Unrelated features, refactors or docs make the claim false. Split them into another PR.
- If the claim is false, or main is not red, give a `major` finding titled `mainfix claim not justified`, say what to split out, and do not approve.
