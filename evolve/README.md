# KeyCode Evolve

A loop that tries to make KeyCode better at a task suite by editing its own
instructions.

The loop runs the agent on small coding tasks, asks a second model why the
failed runs failed, applies a small patch to the agent's prompt, memory or
skills, and keeps the patch only if the agent scores better on tasks the
patch was not written against. Every so often it also rewrites the
instructions of the model that writes the patches.

It does not change KeyCode's code. It changes text files that KeyCode reads.

---

## How it works

### The genome

A genome is a folder of text files:

| File | Seen by | Purpose |
|---|---|---|
| `system.md` | agent | System prompt. Passed to KeyCode as `systemPrompt`, replacing the default base prompt. Tool docs, skills list and environment are still added by KeyCode. |
| `memory.md` | agent | Appended to the system prompt under `# Lessons learned`. Empty in the seed. |
| `skills/<kebab-name>/SKILL.md` | agent | KeyCode skills, with `name` and `description` frontmatter. |
| `reflector.md` | reflector | System prompt of the model that proposes patches. The agent never sees it. |

The seed genome is in `evolve/seed`. Its `system.md` is KeyCode's built-in
base prompt, so the seed behaves like stock KeyCode.

### One iteration

```
            train split                       val split
                |                                 |
  sample batch  v                                 |
  ---------> run agent (1 trial each)             |
                |                                 |
           failed traces                          |
                v                                 |
   reflector (system = reflector.md,              |
     user = frozen prompt: genome, traces,        |
     history, rules, JSON patch format)           |
                |                                 |
           JSON patch                             |
                v                                 |
   validate: allowed paths, <= 3 ops,             |
     <= 4000 changed chars,                       |
     agent-facing genome <= 24000 chars           |
                |                                 v
           candidate genome ---------> score on val (--trials per task)
                                                  |
                                                  v
                                   gate: gain >= epsilon (0.05),
                                         no task drops by >= 0.5,
                                         cost per task <= 1.5x
                                                  |
                                    pass          |          fail
                     +----------------------------+-----------> record, discard
                     v
       score on val a second time and average
       (so one lucky run does not set the bar),
       re-check the gate
                     |
                     v
       save as genomes/vNNNN and best/
```

If a reply has no valid patch, or the patch breaks a rule, the reflector gets
one retry with the error. If no training task failed, the iteration is
skipped.

Every 10 iterations (configurable):

- **Pruning.** The loop tries removing each skill, and clearing the memory,
  one at a time. A removal is kept if the val score holds (it may drop by at
  most half of epsilon) and nothing regresses.
- **Meta-reflection (level 2).** If the last change to `reflector.md` led to a
  lower yield (accepted gain per iteration) than the window before it, it is
  reverted. Otherwise a meta-reflector reads the recent patch history and
  rewrites `reflector.md`, and the next window judges that rewrite.

The test split is used once, at the end: the seed and the best genome are
each scored on it, so you can see whether val gains carry over.

### Levels

| Level | What changes | Who changes it | How it is judged |
|---|---|---|---|
| 0 | The task's code | The agent | The task's check command |
| 1 | `system.md`, `memory.md`, `skills/` | The reflector | The gate, on the val split |
| 2 | `reflector.md` | The meta-reflector | Yield over the next window |

### Mutable and frozen

| Mutable (the loop may edit) | Frozen (the loop cannot edit) |
|---|---|
| `system.md` | Tasks and their files |
| `memory.md` | The check command (the scorer) |
| `skills/<name>/SKILL.md` | The gate (`src/gate.ts`) |
| `reflector.md` (level 2 only) | The evaluator (`src/evaluate.ts`) |
| | Patch rules and limits (`src/genome.ts`) |
| | The reflector's user message and output format (`src/reflector.ts`, `src/meta.ts`) |

---

## Quick start

Build KeyCode, then the evolve layer:

```bash
npm install
npm run evolve:build
```

`npm run evolve -- <options>` is short for `node evolve/dist/cli.js <options>`.

### Simulated run

```bash
node evolve/dist/cli.js --simulate --iterations 30
```

This is a toy. It needs no model and no API key. A simulated task passes far
more often when the genome mentions the task's tags, and the simulated
reflector writes skills that mention them. It tests the plumbing: patching,
the gate, pruning, meta-reflection and the report. It says nothing about
whether real models improve.

### Real run

Local model for both the agent and the reflector:

```bash
node evolve/dist/cli.js --provider ollama --model qwen3-coder
```

A local agent with a hosted reflector, and a spending cap:

```bash
node evolve/dist/cli.js \
  --provider ollama --model qwen3-coder \
  --reflector-provider gemini --reflector-model gemini-2.5-flash \
  --budget 5
```

Providers and keys are configured the same way as for KeyCode itself
(environment variables, `keycode auth`, or `providers` in
`~/.keycode/settings.json`).

A real run is slow. Each iteration runs the train batch once, scores the
candidate on every val task `--trials` times, and scores accepted candidates
again. With the defaults that is up to 8 + 12 + 12 agent runs per iteration,
plus the pruning and test runs.

To use the result with KeyCode, mirror what the runner does:

```bash
[ -d <run>/best/skills ] && cp -r <run>/best/skills/. ~/.keycode/skills/
node dist/cli/index.js --provider ollama \
  --system-prompt "$(cat <run>/best/system.md)" \
  --append-system-prompt "$(printf '# Lessons learned\n\n'; cat <run>/best/memory.md)"
```

---

## CLI options

```
Usage:
  node evolve/dist/cli.js --provider <id> [--model <m>] [options]
  node evolve/dist/cli.js --simulate            (toy run, no API keys)

Options:
  --tasks <dir>               task suite (default evolve/tasks)
  --seed <dir>                starting genome (default evolve/seed)
  --out <dir>                 run folder (default evolve/runs/<timestamp>)
  --provider, --model         model for the agent under test
  --reflector-provider, --reflector-model
                              model that proposes patches (defaults to the agent's)
  --iterations <n>            default 20
  --batch <n>                 training tasks per iteration (default 8)
  --trials <n>                runs per val task per evaluation (default 2)
  --concurrency <n>           parallel agent runs (default 2)
  --epsilon <x>               minimum val gain to keep a patch (default 0.05)
  --meta-every <n>            level-2 reflection interval, 0 = off (default 10)
  --prune-every <n>           pruning interval, 0 = off (default 10)
  --budget <usd>              stop after this total spend
  --task-budget <usd>         cap for one agent run
  --seed-rng <n>              sampling seed (default 1)
```

The meta-reflector uses the same model as the reflector.

---

## Tasks

A task is one JSON file in the tasks folder:

```json
{
  "id": "sum-range",
  "split": "train",
  "tags": ["off-by-one"],
  "prompt": "The tests in lib.test.mjs fail. Find and fix the bug in lib.mjs. Do not change the tests.",
  "files": {
    "lib.mjs": "export function sumRange(a, b) { ... }\n",
    "lib.test.mjs": "import { test } from \"node:test\"; ...\n"
  },
  "check": ["node", "--test"]
}
```

| Field | Required | Meaning |
|---|---|---|
| `id` | yes | Unique name. |
| `split` | yes | `train` (the reflector sees these traces), `val` (the gate scores on these), or `test` (scored once at the end). |
| `prompt` | yes | What the agent is asked to do. |
| `files` | yes | The workspace, keyed by relative path. |
| `check` | yes | Command and arguments run in the workspace after the agent stops. Exit code 0 means pass. |
| `protect` | no | Files restored to their original content before the check runs. Defaults to every path that contains `test`. |
| `timeoutMs` | no | Timeout for the check. Default 60000. |
| `tags` | no | The kind of bug. Used for analysis and by the simulator. |

To add a task, write a new JSON file with a failing check and confirm by hand
that a correct fix makes it pass. Put most new tasks in `train` and `val`.
Keep a few in `test` and do not look at test results while tuning.

The current suite has 21 small JavaScript bug-fix tasks: 10 train, 6 val, 5
test. Tags: `off-by-one`, `edge-case`, `async`, `sorting`, `mutation`,
`parsing`, `floating-point`, `regex`.

---

## Output

Each run writes to `--out` (default `evolve/runs/<timestamp>`):

| File | Contents |
|---|---|
| `history.jsonl` | One line per patch, prune, meta step or invalid reply: iteration, kind, summary, accepted, val delta, gate reasons. |
| `points.json` | Best val score, spend and genome size after each iteration. |
| `summary.json` | Seed and best val, seed and best test, genome versions saved, agent patches kept, total spend. |
| `report.html` | A chart of best val by iteration and the full history table. |
| `genomes/vNNNN/` | Every kept genome, including `v0000` (the seed). |
| `best/` | The latest kept genome. |

---

## Guardrails

- **Held-out scoring.** Patches are written from train traces and judged on
  val. Test is touched once, at the end.
- **Frozen scorer.** The loop cannot edit tasks, checks, the gate, the
  evaluator or the patch rules.
- **Protected tests.** Test files are restored before every check, so editing
  the tests does not pass a task.
- **Small patches.** At most 3 ops and 4000 changed characters per patch. The
  agent-facing genome may not grow past 24000 characters.
- **Path allowlist.** Level 1 may touch `system.md`, `memory.md` and
  `skills/<kebab-name>/SKILL.md`. Level 2 may touch only `reflector.md`.
  `system.md` and `reflector.md` cannot be deleted.
- **Noise control.** A patch must gain at least epsilon, break no task, and
  cost at most 1.5x per task. A first evaluation screens on gain alone; a
  patch that passes is scored again, the two are averaged, and the full gate
  (regressions included) runs on the average.
- **Pruning.** Skills and memory that stop helping are removed.
- **Isolated runs.** Each agent run gets a throwaway workspace and a
  throwaway KeyCode home. Only provider settings and `credentials.json` are
  copied in, so your own skills, hooks, memory and permission rules do not
  affect the score. The workspace is not trusted, so a task's own `.keycode/`
  or `.claude/` folder cannot change settings or skills.
- **Restricted tools.** The agent runs with `permissionMode: dontAsk` and
  these allow rules: `Read`, `Glob`, `Grep`, `Edit`, `Write`, `Bash(node *)`,
  `Bash(ls*)`, and the same `node` and listing commands through the PowerShell tool on Windows. Anything else is denied. KeyCode's sandbox is on, with network
  off.
- **Budget.** `--budget` stops the loop when total spend passes the cap.
  `--task-budget` caps a single agent run.

---

## Known limits

- **Isolation is KeyCode's, not a container.** The tool restrictions are
  KeyCode's permission policy, and the sandbox is KeyCode's sandbox (see the
  main README for how it is enforced on each platform). There is no VM or
  container. The check command runs outside KeyCode's sandbox, with your
  user's privileges, on code the agent wrote. Run untrusted task suites or
  models in a disposable machine.
- **Scores are noisy.** Small models pass and fail the same task at random.
  With 6 val tasks and 2 trials, one flaky run moves the score by about 0.08,
  and two flaky runs of one task in the averaged re-score count as a
  regression. Raise `--trials` if results jump around.
- **The checks can be gamed.** Restoring the test files stops the obvious
  trick, but code that, for example, exits early with status 0 would still
  pass. Read accepted patches and the best genome before you use them.
- **Meta reverts are confounded.** Yield usually falls as the easy fixes run
  out, so a good `reflector.md` rewrite can be reverted only because it came
  later.
- **The suite is small.** 21 tasks is enough to test the loop, not to measure
  a model. Expect a plateau within a few iterations. Add tasks for anything
  you care about.
- **Reflector cost may be missing.** When a provider reports no pricing (for
  example a local model), reflector and meta-reflector calls count as $0
  against `--budget`.
- **Budget is checked between steps.** A step that has started finishes, and
  the final test scoring always runs, so total spend can pass `--budget`.
- **Two levels only.** The meta-reflector's own instructions are fixed.
  Levels beyond 2 are not supported.
