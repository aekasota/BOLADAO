import type { Drawing } from "../active";
import { ACTIONS } from "./actions";
import { BASE } from "./base";
import { FILES } from "./files";

export const DRAWINGS: Record<string, Drawing> = { ...BASE, ...ACTIONS, ...FILES };
