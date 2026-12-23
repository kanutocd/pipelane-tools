# Guide for coding agents

Read `docs/plan.md` (locked scope) and `docs/decisions.md` before changing code.

## Workflow

1. Work on the first unticked phase in the plan. Do not start a later one.
2. Write the test first where behavior is defined by the plan.
3. Run `scripts/check.sh`. Report only what you ran and saw.
4. Tick a phase only when its "Done when" is met and CI is green.
5. Do not tag, publish or push unless asked.

## Design rules

- OS pipes between tools, pipelane inside each tool.
- stdout carries data only. Errors and reports go to stderr.
- One bad file does not stop a run. A broken pipe stops quietly.
- Add to `pipelane-tools-core` only when a second binary needs the code.
- No `unsafe`, and no `unwrap` outside tests.
- New dependencies need a reason in the commit message. Use versions at least 14 days old.

## pipelane behavior to design around

- In `*_ordered_n` stages, a lane that is not next in line stops after about two batches of output.
  Batches without output stop running ahead after about 64.
- A source blocked in a read cannot be cancelled. After an early stop on stdin, flush and exit.
- A terminal joins its threads. Long work inside one item must check a stop flag.
- `stream_batched` waits to fill a batch. Use batch size 1 for live input.
- Unordered multi-lane stages interleave output, so keep chunks line-aligned.
- Terminals cannot be called on a `tee` branch input.
