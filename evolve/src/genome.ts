import { createHash } from "node:crypto";
import { mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import type { Genome, Patch, PatchOp } from "./types.js";

/** Paths the task-level reflector may change. */
export const AGENT_PATHS = [/^system\.md$/, /^memory\.md$/, /^skills\/[a-z0-9][a-z0-9-]{0,40}\/SKILL\.md$/];
/** Paths the meta-reflector may change. */
export const META_PATHS = [/^reflector\.md$/];

export interface PatchLimits {
  maxOps: number;
  /** Characters added or removed by the patch, summed over its ops. */
  maxChangedChars: number;
  /** Total size of the agent-facing genome after the patch. Stops prompt bloat. */
  maxGenomeChars: number;
}

export const DEFAULT_LIMITS: PatchLimits = { maxOps: 3, maxChangedChars: 4000, maxGenomeChars: 24000 };

export function loadGenome(dir: string): Genome {
  const genome: Genome = {};
  const walk = (current: string): void => {
    for (const entry of readdirSync(current).sort()) {
      const path = join(current, entry);
      if (statSync(path).isDirectory()) walk(path);
      else if (/\.(md|json)$/.test(entry)) {
        genome[relative(dir, path).replaceAll("\\", "/")] = readFileSync(path, "utf8");
      }
    }
  };
  walk(dir);
  return genome;
}

export function saveGenome(dir: string, genome: Genome): void {
  rmSync(dir, { recursive: true, force: true });
  for (const [path, content] of Object.entries(genome)) {
    const target = join(dir, path);
    mkdirSync(dirname(target), { recursive: true });
    writeFileSync(target, content);
  }
}

export function genomeHash(genome: Genome): string {
  const hash = createHash("sha256");
  for (const key of Object.keys(genome).sort()) hash.update(`${key}\0${genome[key]}\0`);
  return hash.digest("hex").slice(0, 12);
}

/** Size of everything the agent sees (reflector.md and config are excluded). */
export function agentChars(genome: Genome): number {
  return Object.entries(genome)
    .filter(([path]) => AGENT_PATHS.some((re) => re.test(path)))
    .reduce((sum, [, content]) => sum + content.length, 0);
}

export function skillNames(genome: Genome): string[] {
  return Object.keys(genome)
    .map((path) => /^skills\/([^/]+)\/SKILL\.md$/.exec(path)?.[1])
    .filter((name): name is string => name !== undefined);
}

function changedChars(genome: Genome, op: PatchOp): number {
  switch (op.op) {
    case "write":
      return Math.max(op.content.length, genome[op.path]?.length ?? 0);
    case "replace":
      return op.old.length + op.new.length;
    case "delete":
      return genome[op.path]?.length ?? 0;
  }
}

export class PatchError extends Error {}

/**
 * Applies a patch to a copy of the genome. Throws PatchError when the patch
 * touches a path outside `allowed`, breaks a limit, or does not apply.
 */
export function applyPatch(
  genome: Genome,
  patch: Patch,
  allowed: RegExp[] = AGENT_PATHS,
  limits: PatchLimits = DEFAULT_LIMITS,
): Genome {
  if (patch.ops.length === 0) throw new PatchError("patch has no ops");
  if (patch.ops.length > limits.maxOps) throw new PatchError(`patch has ${patch.ops.length} ops; limit ${limits.maxOps}`);
  const next: Genome = { ...genome };
  let changed = 0;
  for (const op of patch.ops) {
    if (!allowed.some((re) => re.test(op.path))) throw new PatchError(`path not allowed: ${op.path}`);
    changed += changedChars(next, op);
    switch (op.op) {
      case "write":
        next[op.path] = op.content;
        break;
      case "replace": {
        const current = next[op.path];
        if (current === undefined) throw new PatchError(`replace on missing file: ${op.path}`);
        const first = current.indexOf(op.old);
        if (op.old.length === 0 || first < 0) throw new PatchError(`old text not found in ${op.path}`);
        if (current.indexOf(op.old, first + 1) >= 0) throw new PatchError(`old text not unique in ${op.path}`);
        next[op.path] = current.slice(0, first) + op.new + current.slice(first + op.old.length);
        break;
      }
      case "delete":
        if (next[op.path] === undefined) throw new PatchError(`delete on missing file: ${op.path}`);
        if (op.path === "system.md" || op.path === "reflector.md") throw new PatchError(`${op.path} cannot be deleted`);
        delete next[op.path];
        break;
    }
  }
  if (changed > limits.maxChangedChars) throw new PatchError(`patch changes ${changed} chars; limit ${limits.maxChangedChars}`);
  const size = agentChars(next);
  if (size > limits.maxGenomeChars && size > agentChars(genome)) {
    throw new PatchError(`genome would grow to ${size} chars; limit ${limits.maxGenomeChars}`);
  }
  return next;
}
