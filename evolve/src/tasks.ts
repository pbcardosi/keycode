import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { Split, Task } from "./types.js";

const SPLITS: Split[] = ["train", "val", "test"];

/** Loads every `<dir>/<id>.json` task file. */
export function loadTasks(dir: string): Task[] {
  const tasks = readdirSync(dir)
    .filter((name) => name.endsWith(".json"))
    .sort()
    .map((name) => {
      const raw = JSON.parse(readFileSync(join(dir, name), "utf8")) as Partial<Task>;
      if (typeof raw.id !== "string" || typeof raw.prompt !== "string" || !SPLITS.includes(raw.split as Split)) {
        throw new Error(`invalid task file ${name}: needs id, prompt and split`);
      }
      if (raw.files === undefined || !Array.isArray(raw.check) || raw.check.length === 0) {
        throw new Error(`invalid task file ${name}: needs files and check`);
      }
      return raw as Task;
    });
  const ids = new Set<string>();
  for (const task of tasks) {
    if (ids.has(task.id)) throw new Error(`duplicate task id ${task.id}`);
    ids.add(task.id);
  }
  return tasks;
}

export function bySplit(tasks: Task[], split: Split): Task[] {
  return tasks.filter((task) => task.split === split);
}
