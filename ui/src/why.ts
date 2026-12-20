import type { Why } from "./bindings/Why";

/** Each reason, worded as what follows "won the point". */
export const WHYS: [Why, string][] = [
  ["ace", "Serve not received"],
  ["kill", "Attack not dug"],
  ["block", "Blocked them"],
  ["serve_error", "They missed the serve"],
  ["attack_error", "They hit out or into the net"],
  ["ball_error", "They lost the ball"],
  ["net_touch", "They touched the net"],
  ["fault", "Other fault by them"],
  ["unclear", "Not clear"],
];

export const whyText = (why: Why) => WHYS.find(([w]) => w === why)![1];
