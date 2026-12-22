#!/usr/bin/env node
/** Writes desktop/presets.json from the presets KeyCode runs on. Run after `npm run build`. */
import { writeFileSync } from "node:fs";
import { PRESETS } from "../dist/providers/presets.js";

const presets = Object.values(PRESETS).map(
  ({ id, displayName, kind, baseUrl, apiKeyEnv, defaultModel, models, local }) => ({
    id, displayName, kind, baseUrl, apiKeyEnv, defaultModel, models, local,
  }),
);
writeFileSync(new URL("../desktop/presets.json", import.meta.url), `${JSON.stringify(presets, null, 2)}\n`);
