import makePlain, { Gauge, counter as ticks, type Plain } from "./shapes.js";
import * as shapes from "./shapes.js";
import type { Shape } from "./shapes.js";
export { Gauge, counter as count } from "./shapes.js";
export * as allShapes from "./shapes.js";
export * from "./shapes.js";
export { ticks };
import "./shapes.js";

export const samples: [Plain, Shape, number] = [makePlain(), new Gauge(1), ticks];
export const current = shapes.counter;
export const loadShapes = () => import("./shapes.js");

import /* 🦀 */ "./unavailable.js";
