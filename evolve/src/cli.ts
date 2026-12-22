#!/usr/bin/env node
import { resolve } from "node:path";
import { parseArgs } from "node:util";
import { loadGenome } from "./genome.js";
import { evolve } from "./loop.js";
import { providerComplete } from "./reflector.js";
import { keycodeRunner } from "./runner.js";
import { simulatedMeta, simulatedReflector, simulatedRunner } from "./simulate.js";
import { loadTasks } from "./tasks.js";

const HELP = `keycode-evolve: improve KeyCode's prompt, memory and skills against a task suite.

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
`;

const { values } = parseArgs({
  options: {
    tasks: { type: "string", default: "evolve/tasks" },
    seed: { type: "string", default: "evolve/seed" },
    out: { type: "string" },
    provider: { type: "string" },
    model: { type: "string" },
    "reflector-provider": { type: "string" },
    "reflector-model": { type: "string" },
    iterations: { type: "string", default: "20" },
    batch: { type: "string", default: "8" },
    trials: { type: "string", default: "2" },
    concurrency: { type: "string", default: "2" },
    epsilon: { type: "string", default: "0.05" },
    "meta-every": { type: "string", default: "10" },
    "prune-every": { type: "string", default: "10" },
    budget: { type: "string" },
    "task-budget": { type: "string" },
    "seed-rng": { type: "string", default: "1" },
    simulate: { type: "boolean", default: false },
    help: { type: "boolean", default: false },
  },
});

if (values.help || (!values.simulate && values.provider === undefined)) {
  process.stdout.write(HELP);
  process.exit(values.help ? 0 : 2);
}

const num = (value: string | undefined, name: string): number => {
  const parsed = Number(value);
  if (!Number.isFinite(parsed)) throw new Error(`--${name} must be a number`);
  return parsed;
};

const tasks = loadTasks(resolve(values.tasks));
const seed = loadGenome(resolve(values.seed));
const outDir = resolve(values.out ?? `evolve/runs/${new Date().toISOString().replace(/[:.]/g, "-")}`);
const provider = values.provider ?? "";
const reflectorProvider = values["reflector-provider"] ?? provider;
const reflectorModel = values["reflector-model"] ?? (values["reflector-provider"] === undefined ? values.model : undefined);

const result = await evolve({
  tasks,
  seed,
  outDir,
  runner: values.simulate
    ? simulatedRunner()
    : keycodeRunner({
        provider,
        model: values.model,
        maxBudgetUsd: values["task-budget"] === undefined ? undefined : num(values["task-budget"], "task-budget"),
      }),
  reflect: values.simulate ? simulatedReflector(tasks) : providerComplete(reflectorProvider, reflectorModel),
  meta: values.simulate ? simulatedMeta() : undefined,
  iterations: num(values.iterations, "iterations"),
  trainBatch: num(values.batch, "batch"),
  trials: num(values.trials, "trials"),
  concurrency: num(values.concurrency, "concurrency"),
  gate: { epsilon: num(values.epsilon, "epsilon"), regressionDrop: 0.5, maxRegressions: 0, maxCostRatio: 1.5 },
  metaEvery: num(values["meta-every"], "meta-every"),
  pruneEvery: num(values["prune-every"], "prune-every"),
  maxTotalUsd: values.budget === undefined ? undefined : num(values.budget, "budget"),
  rngSeed: num(values["seed-rng"], "seed-rng"),
  log: (line) => process.stdout.write(`${line}\n`),
});

process.stdout.write(`\nBest genome: ${outDir}/best\nReport: ${outDir}/report.html\n`);
process.stdout.write(`Validation ${result.points[0]?.val.toFixed(3)} -> ${result.bestVal.mean.toFixed(3)}; test ${result.seedTest.mean.toFixed(3)} -> ${result.bestTest.mean.toFixed(3)}\n`);
